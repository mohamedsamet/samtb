//! Native playback engine backed by mpv.
//!
//! Tauri's Linux webview (WebKitGTK + GStreamer) only exposes a small subset of
//! codecs through Media Source Extensions. mpv decodes almost everything
//! natively (H.264, HEVC, MPEG-2, AC-3/E-AC-3, MP2, DTS, ...) and can use
//! hardware acceleration, so no `ffmpeg` proxy/transcode is needed.
//!
//! This module runs mpv as a child process and drives it over its JSON IPC
//! socket. On X11 the video is embedded in the app via `--wid` (see
//! `embed.rs`); the Svelte UI mirrors mpv's state through Tauri events and
//! sends commands back over the socket.

use serde::Serialize;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tracing::{info, warn};

use crate::BROWSER_UA;

/// Tauri event carrying raw mpv IPC messages to the frontend.
pub const MPV_EVENT: &str = "mpv-event";

/// Process + IPC state of the running mpv instance.
#[derive(Default)]
pub struct MpvController {
    child: Option<Child>,
    socket_path: Option<PathBuf>,
    log_path: Option<PathBuf>,
    /// Bumped on every start/stop so stale event readers stop emitting.
    generation: u64,
}

pub type MpvState = Arc<Mutex<MpvController>>;

static REQUEST_ID: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, Serialize)]
pub struct MpvAvailability {
    pub available: bool,
    pub binary: String,
    pub version: String,
    pub source: String,
}

#[derive(Debug, Serialize)]
pub struct MpvStartInfo {
    pub binary: String,
    pub pid: u32,
    pub socket: String,
    pub log: String,
}

// ---------------------------------------------------------------------------
// Locating mpv
// ---------------------------------------------------------------------------

/// Resolve the mpv executable.
///
/// Order:
/// 1. `IPTV_MPV_BIN` (escape hatch / test override)
/// 2. `tools/mpv/usr/bin/mpv` relative to the working dir or binary ancestors
///    (dev workflow and local `scripts/setup-mpv.sh` installs)
/// 3. `resources/mpv/usr/bin/mpv` next to the installed bundle (`apt .deb`)
/// 4. well-known system locations and then `PATH`
pub fn resolve_mpv_binary(app: &AppHandle) -> Option<(PathBuf, &'static str)> {
    if let Ok(raw) = std::env::var("IPTV_MPV_BIN") {
        let path = PathBuf::from(raw);
        if path.is_file() {
            return Some((path, "IPTV_MPV_BIN"));
        }
    }

    let mut candidates: Vec<(PathBuf, &'static str)> = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push((cwd.join("tools/mpv/usr/bin/mpv"), "local"));
        candidates.push((cwd.join("../tools/mpv/usr/bin/mpv"), "local"));
    }
    if let Ok(exe) = std::env::current_exe() {
        for ancestor in exe.ancestors().take(12) {
            candidates.push((ancestor.join("tools/mpv/usr/bin/mpv"), "local"));
        }
    }
    if let Ok(resource_dir) = app.path().resource_dir() {
        // Tauri preserves the globbed path under the resource dir, so
        // `resources/mpv/**/*` lands at `<resource_dir>/resources/mpv/...`
        // on Linux (`/usr/lib/<Product>/resources/mpv/...`). Probe the
        // adjacent layout too to be tolerant of bundler differences.
        candidates.push((resource_dir.join("resources/mpv/usr/bin/mpv"), "bundled"));
        candidates.push((resource_dir.join("mpv/usr/bin/mpv"), "bundled"));
        if let Some(parent) = resource_dir.parent() {
            candidates.push((parent.join("resources/mpv/usr/bin/mpv"), "bundled"));
        }
    }
    candidates.push((PathBuf::from("/usr/bin/mpv"), "system"));
    candidates.push((PathBuf::from("/usr/local/bin/mpv"), "system"));
    for (candidate, source) in candidates {
        if candidate.is_file() {
            return Some((candidate, source));
        }
    }

    if let Ok(path_var) = std::env::var("PATH") {
        for dir in path_var.split(':') {
            if dir.is_empty() {
                continue;
            }
            let candidate = Path::new(dir).join("mpv");
            if candidate.is_file() {
                return Some((candidate, "PATH"));
            }
        }
    }

    None
}

/// When mpv was extracted from `.deb` files into `tools/mpv`, its shared
/// libraries live next to the binary and are not in the loader's default path.
fn local_mpv_library_path(binary: &Path) -> Option<String> {
    // .../tools/mpv/usr/bin/mpv -> .../tools/mpv
    let root = binary.parent()?.parent()?.parent()?;
    let lib = root.join("usr/lib");
    if !lib.is_dir() {
        return None;
    }

    let mut dirs: Vec<PathBuf> = vec![lib.clone()];
    if let Ok(entries) = std::fs::read_dir(&lib) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                dirs.push(path);
            }
        }
    }

    let mut joined = dirs
        .iter()
        .map(|p| p.display().to_string())
        .collect::<Vec<_>>()
        .join(":");
    if let Ok(existing) = std::env::var("LD_LIBRARY_PATH") {
        if !existing.is_empty() {
            joined.push(':');
            joined.push_str(&existing);
        }
    }
    Some(joined)
}

fn probe_version(binary: &Path) -> String {
    let mut cmd = Command::new(binary);
    cmd.arg("--version");
    if let Some(lib) = local_mpv_library_path(binary) {
        cmd.env("LD_LIBRARY_PATH", lib);
    }
    match cmd.output() {
        Ok(out) => String::from_utf8_lossy(&out.stdout)
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .to_string(),
        Err(_) => String::new(),
    }
}

#[tauri::command]
pub fn mpv_available(app: AppHandle) -> MpvAvailability {
    match resolve_mpv_binary(&app) {
        Some((binary, source)) => {
            let version = probe_version(&binary);
            let version_label = if version.is_empty() {
                "unknown"
            } else {
                version.as_str()
            };
            info!(
                binary = %binary.display(),
                source = %source,
                version = %version_label,
                "mpv available"
            );
            MpvAvailability {
                available: true,
                version,
                binary: binary.display().to_string(),
                source: source.to_string(),
            }
        }
        None => {
            warn!("mpv not found (install mpv or run scripts/setup-mpv.sh)");
            MpvAvailability {
                available: false,
                binary: String::new(),
                version: String::new(),
                source: String::new(),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// IPC helpers
// ---------------------------------------------------------------------------

fn send_raw(socket: &Path, payload: &Value) -> crate::Result<Value> {
    let mut stream = UnixStream::connect(socket)
        .map_err(|e| format!("Cannot connect to mpv IPC ({}): {}", socket.display(), e))?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
    stream.set_write_timeout(Some(Duration::from_secs(5))).ok();

    let mut line = serde_json::to_vec(payload)?;
    line.push(b'\n');
    stream
        .write_all(&line)
        .map_err(|e| format!("Cannot write to mpv: {}", e))?;

    let mut reader = BufReader::new(stream);
    let mut buf = String::new();
    loop {
        buf.clear();
        match reader.read_line(&mut buf) {
            Ok(0) => return Err("mpv closed the IPC connection".into()),
            Ok(_) => {}
            Err(e) => return Err(format!("Cannot read mpv reply: {}", e).into()),
        }
        let trimmed = buf.trim();
        if trimmed.is_empty() {
            continue;
        }
        let value: Value = match serde_json::from_str(trimmed) {
            Ok(value) => value,
            Err(_) => continue,
        };
        // Replies carry the request id we set; asynchronous events do not.
        if value.get("request_id").is_some() {
            return Ok(value);
        }
    }
}

/// Fire-and-forget write used when stopping mpv (it may already be gone).
fn send_no_reply(socket: &Path, payload: &Value) {
    if let Ok(mut stream) = UnixStream::connect(socket) {
        let _ = stream.set_write_timeout(Some(Duration::from_millis(300)));
        if let Ok(mut line) = serde_json::to_vec(payload) {
            line.push(b'\n');
            let _ = stream.write_all(&line);
        }
    }
}

fn command_blocking(socket: &Path, args: Vec<Value>) -> crate::Result<Value> {
    let id = REQUEST_ID.fetch_add(1, Ordering::Relaxed);
    let reply = send_raw(socket, &json!({ "command": args, "request_id": id }))?;
    match reply.get("error").and_then(|v| v.as_str()) {
        Some("success") => Ok(reply),
        Some(err) => Err(format!("mpv command failed: {}", err).into()),
        None => Err("mpv returned an unexpected reply".into()),
    }
}

fn current_socket(app: &AppHandle) -> crate::Result<PathBuf> {
    let state = app.state::<MpvState>();
    let guard = state
        .lock()
        .map_err(|_| "mpv state lock poisoned".to_string())?;
    guard
        .socket_path
        .clone()
        .ok_or_else(|| "mpv is not running".into())
}

#[tauri::command]
pub async fn mpv_command(app: AppHandle, args: Vec<Value>) -> crate::Result<Value> {
    let socket = current_socket(&app)?;
    tokio::task::spawn_blocking(move || command_blocking(&socket, args))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn mpv_get_property(app: AppHandle, name: String) -> crate::Result<Value> {
    let socket = current_socket(&app)?;
    let reply = tokio::task::spawn_blocking(move || {
        command_blocking(&socket, vec![json!("get_property"), json!(name)])
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(reply.get("data").cloned().unwrap_or(Value::Null))
}

#[tauri::command]
pub async fn mpv_set_property(app: AppHandle, name: String, value: Value) -> crate::Result<()> {
    let socket = current_socket(&app)?;
    tokio::task::spawn_blocking(move || {
        command_blocking(&socket, vec![json!("set_property"), json!(name), value]).map(|_| ())
    })
    .await
    .map_err(|e| e.to_string())?
}

// ---------------------------------------------------------------------------
// Lifecycle
// ---------------------------------------------------------------------------

fn stop_locked(controller: &mut MpvController) {
    // Invalidate the current event reader before tearing the process down.
    controller.generation = controller.generation.wrapping_add(1);

    if let Some(socket) = controller.socket_path.take() {
        send_no_reply(&socket, &json!({ "command": ["quit"] }));
        let _ = std::fs::remove_file(&socket);
    }

    if let Some(mut child) = controller.child.take() {
        let deadline = Instant::now() + Duration::from_millis(350);
        loop {
            match child.try_wait() {
                Ok(Some(_)) => break,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
            }
        }
    }

    controller.log_path = None;
}

/// Called from the Tauri run loop when the app is about to exit.
pub fn stop_for_exit(controller: &mut MpvController) {
    stop_locked(controller);
}

#[tauri::command]
pub async fn mpv_stop(app: AppHandle) -> crate::Result<()> {
    // `stop_locked` polls the child with a short sleep, so keep it off the
    // async workers.
    tokio::task::spawn_blocking(move || {
        let state = app.state::<MpvState>();
        let mut guard = state
            .lock()
            .map_err(|_| "mpv state lock poisoned".to_string())?;
        stop_locked(&mut guard);
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

fn referrer_for(url: &str) -> Option<String> {
    let parsed = url::Url::parse(url).ok()?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return None;
    }
    let origin = parsed.origin().ascii_serialization();
    if origin == "null" || origin.is_empty() {
        None
    } else {
        Some(origin)
    }
}

fn headless() -> bool {
    std::env::var("IPTV_MPV_HEADLESS").ok().as_deref() == Some("1")
}

/// Where and how mpv should render. Grouping these keeps `build_mpv_command`
/// below clippy's argument-count limit and makes the call sites self-describing.
#[derive(Clone, Copy, Default)]
struct MpvOutput<'a> {
    /// X11 window id to embed into; `None` lets mpv open its own window.
    wid: Option<&'a str>,
    /// Start in fullscreen (ignored when headless).
    fullscreen: bool,
    /// Decode without any video/audio output (used by the IPC test).
    headless: bool,
}

/// Build the mpv command line. Kept separate from spawning so it can be
/// unit-tested without a display.
fn build_mpv_command(
    binary: &Path,
    socket: &Path,
    log: &Path,
    url: &str,
    title: Option<&str>,
    start_time: Option<f64>,
    output: MpvOutput<'_>,
) -> Command {
    let mut cmd = Command::new(binary);
    cmd.arg(format!("--input-ipc-server={}", socket.display()));
    cmd.args(["--no-terminal", "--msg-level=all=info"])
        .arg(format!("--log-file={}", log.display()));

    if output.headless {
        cmd.args(["--vo=null", "--ao=null", "--force-window=no"]);
    } else if let Some(id) = output.wid {
        // Render into the X11 child window created by embed.rs.
        cmd.arg(format!("--wid={}", id));
        // Keep mpv's OSC so hovering the video shows native controls
        // (pause, seek, volume, fullscreen) directly on top of the stream.
        cmd.args(["--osc=yes", "--osd-level=1", "--osd-duration=2000"]);
    } else {
        cmd.args([
            "--force-window=immediate",
            "--autofit=85%x85%",
            "--osc=yes",
            "--osd-level=1",
            "--osd-duration=2000",
        ]);
    }

    cmd.args([
        "--keep-open=yes",
        "--idle=no",
        "--hwdec=auto-safe",
        "--cache=yes",
        "--demuxer-max-bytes=150MiB",
        "--demuxer-readahead-secs=20",
        "--network-timeout=30",
    ]);

    cmd.arg(format!("--user-agent={}", BROWSER_UA));
    if let Some(referrer) = referrer_for(url) {
        cmd.arg(format!("--referrer={}", referrer));
    }
    if let Some(title) = title {
        if !title.is_empty() {
            cmd.arg(format!("--title={}", title));
        }
    }
    if let Some(t) = start_time {
        if t > 0.5 {
            cmd.arg(format!("--start={:.3}", t));
        }
    }
    if output.fullscreen && !output.headless {
        cmd.arg("--fullscreen");
    }

    // `--` stops option parsing so URLs containing dashes stay intact.
    cmd.arg("--").arg(url);

    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());

    if let Some(lib) = local_mpv_library_path(binary) {
        cmd.env("LD_LIBRARY_PATH", lib);
    }

    cmd
}

fn tail_file(path: &Path, lines: usize) -> String {
    let Ok(content) = std::fs::read_to_string(path) else {
        return String::new();
    };
    let all: Vec<&str> = content.lines().collect();
    let start = all.len().saturating_sub(lines);
    all[start..].join("\n")
}

/// Remove mpv sockets/logs left behind by crashed runs (older than a day).
fn cleanup_stale_temp_files() {
    let dir = std::env::temp_dir();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return;
    };
    let cutoff = std::time::SystemTime::now() - Duration::from_secs(24 * 60 * 60);
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if !name.starts_with("iptv-mpv-") {
            continue;
        }
        if !(name.ends_with(".log") || name.ends_with(".sock")) {
            continue;
        }
        let stale = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .map(|modified| modified < cutoff)
            .unwrap_or(false);
        if stale {
            let _ = std::fs::remove_file(&path);
        }
    }
}

#[tauri::command]
pub async fn mpv_start(
    app: AppHandle,
    url: String,
    title: Option<String>,
    start_time: Option<f64>,
    fullscreen: Option<bool>,
) -> crate::Result<MpvStartInfo> {
    tokio::task::spawn_blocking(move || start_blocking(&app, url, title, start_time, fullscreen))
        .await
        .map_err(|e| e.to_string())?
}

fn start_blocking(
    app: &AppHandle,
    url: String,
    title: Option<String>,
    start_time: Option<f64>,
    fullscreen: Option<bool>,
) -> crate::Result<MpvStartInfo> {
    cleanup_stale_temp_files();
    let (binary, _source) = resolve_mpv_binary(app).ok_or_else(|| {
        "mpv is not installed. Run `scripts/setup-mpv.sh` from the project root, or install the `mpv` package."
            .to_string()
    })?;

    let state = app.state::<MpvState>();
    let mut guard = state
        .lock()
        .map_err(|_| "mpv state lock poisoned".to_string())?;
    stop_locked(&mut guard);

    guard.generation = guard.generation.wrapping_add(1);
    let generation = guard.generation;

    let socket_path = std::env::temp_dir().join(format!(
        "iptv-mpv-{}-{}.sock",
        std::process::id(),
        generation
    ));
    let log_path = std::env::temp_dir().join(format!(
        "iptv-mpv-{}-{}.log",
        std::process::id(),
        generation
    ));
    let _ = std::fs::remove_file(&socket_path);
    let _ = std::fs::remove_file(&log_path);

    let wid = crate::embed::current_wid();
    let mut cmd = build_mpv_command(
        &binary,
        &socket_path,
        &log_path,
        &url,
        title.as_deref(),
        start_time,
        MpvOutput {
            wid: wid.as_deref(),
            fullscreen: fullscreen.unwrap_or(false),
            headless: headless(),
        },
    );

    let child = cmd
        .spawn()
        .map_err(|e| format!("Failed to start mpv ({}): {}", binary.display(), e))?;
    let pid = child.id();

    guard.child = Some(child);
    guard.socket_path = Some(socket_path.clone());
    guard.log_path = Some(log_path.clone());
    drop(guard);

    // Wait for the IPC socket to appear. mpv needs a moment to initialise.
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        if socket_path.exists() {
            break;
        }

        if Instant::now() >= deadline {
            let log = tail_file(&log_path, 40);
            if let Ok(mut guard) = state.lock() {
                stop_locked(&mut guard);
            }
            return Err(format!(
                "mpv did not open its IPC socket in time.{}",
                if log.is_empty() {
                    String::new()
                } else {
                    format!("\n{}", log)
                }
            )
            .into());
        }

        if let Ok(mut guard) = state.lock() {
            if let Some(child) = guard.child.as_mut() {
                if let Ok(Some(status)) = child.try_wait() {
                    let _ = guard.child.take();
                    guard.socket_path = None;
                    let log = tail_file(&log_path, 40);
                    return Err(format!(
                        "mpv exited immediately ({}).{}",
                        status,
                        if log.is_empty() {
                            String::new()
                        } else {
                            format!("\n{}", log)
                        }
                    )
                    .into());
                }
            }
        }

        std::thread::sleep(Duration::from_millis(40));
    }

    spawn_event_reader(app.clone(), socket_path.clone(), generation);

    Ok(MpvStartInfo {
        binary: binary.display().to_string(),
        pid,
        socket: socket_path.display().to_string(),
        log: log_path.display().to_string(),
    })
}

// ---------------------------------------------------------------------------
// Event pump
// ---------------------------------------------------------------------------

fn connect_with_retry(socket: &Path) -> Option<UnixStream> {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        if let Ok(stream) = UnixStream::connect(socket) {
            return Some(stream);
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn emit_exited(app: &AppHandle, generation: u64) {
    let state = app.state::<MpvState>();
    let current = state.lock().map(|guard| guard.generation).unwrap_or(0);
    if current == generation {
        let _ = app.emit(
            MPV_EVENT,
            json!({ "event": "mpv-exited", "generation": generation }),
        );
    }
}

fn spawn_event_reader(app: AppHandle, socket: PathBuf, generation: u64) {
    std::thread::spawn(move || {
        let Some(stream) = connect_with_retry(&socket) else {
            emit_exited(&app, generation);
            return;
        };

        // Properties the UI mirrors. Observations are per-client, so this
        // reader owns its own subscription set.
        let observed = [
            "time-pos",
            "duration",
            "pause",
            "volume",
            "mute",
            "fullscreen",
            "ontop",
            "idle-active",
            "eof-reached",
            "media-title",
            "video-format",
            "video-params",
            "width",
            "height",
            "dwidth",
            "dheight",
            "audio-codec-name",
            "audio-params",
            "paused-for-cache",
            "demuxer-cache-time",
            "demuxer-cache-state",
            "demuxer-via-network",
            "path",
            "core-idle",
        ];

        if let Ok(mut writer) = stream.try_clone() {
            for (index, name) in observed.iter().enumerate() {
                let payload = json!({
                    "command": ["observe_property", index + 1, name],
                });
                if let Ok(mut line) = serde_json::to_vec(&payload) {
                    line.push(b'\n');
                    if writer.write_all(&line).is_err() {
                        break;
                    }
                }
            }
            let _ = writer.flush();
        }

        let reader = BufReader::new(stream);
        let mut last_time_emit = Instant::now() - Duration::from_secs(1);

        for line in reader.lines() {
            let Ok(line) = line else { break };
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let Ok(mut value) = serde_json::from_str::<Value>(trimmed) else {
                continue;
            };

            // A new start/stop replaced us: stop emitting stale state.
            let state = app.state::<MpvState>();
            let current = state.lock().map(|guard| guard.generation).unwrap_or(0);
            if current != generation {
                return;
            }

            if value.get("event").and_then(|v| v.as_str()) == Some("property-change")
                && value.get("name").and_then(|v| v.as_str()) == Some("time-pos")
            {
                // mpv emits time-pos ~25x/s; 4x/s is enough for the UI.
                if last_time_emit.elapsed() < Duration::from_millis(250) {
                    continue;
                }
                last_time_emit = Instant::now();
            }

            if let Some(object) = value.as_object_mut() {
                object.insert("generation".to_string(), json!(generation));
            }
            let _ = app.emit(MPV_EVENT, value);
        }

        emit_exited(&app, generation);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn referrer_keeps_origin_only() {
        assert_eq!(
            referrer_for("http://example.com:8080/live/user/pass/1.m3u8"),
            Some("http://example.com:8080".to_string())
        );
        assert_eq!(referrer_for("file:///tmp/x.mkv"), None);
    }

    #[test]
    fn mpv_args_include_native_playback_options() {
        let cmd = build_mpv_command(
            Path::new("/usr/bin/mpv"),
            Path::new("/tmp/test.sock"),
            Path::new("/tmp/test.log"),
            "http://example.com/live/u/p/1.m3u8",
            Some("Test channel"),
            Some(12.0),
            MpvOutput::default(),
        );
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().to_string())
            .collect();
        let joined = args.join(" ");

        assert!(joined.contains("--input-ipc-server=/tmp/test.sock"));
        assert!(joined.contains("--keep-open=yes"));
        assert!(joined.contains("--hwdec=auto-safe"));
        assert!(joined.contains("--referrer=http://example.com"));
        assert!(joined.contains("--start=12.000"));
        assert!(joined.ends_with("-- http://example.com/live/u/p/1.m3u8"));
    }

    #[test]
    fn mpv_args_embed_into_parent_window() {
        let cmd = build_mpv_command(
            Path::new("/usr/bin/mpv"),
            Path::new("/tmp/test.sock"),
            Path::new("/tmp/test.log"),
            "http://example.com/live/u/p/1.m3u8",
            None,
            None,
            MpvOutput {
                wid: Some("12345678"),
                ..Default::default()
            },
        );
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().to_string())
            .collect();
        let joined = args.join(" ");
        assert!(joined.contains("--wid=12345678"));
        assert!(!joined.contains("--autofit"));
        assert!(!joined.contains("--force-window"));
    }

    #[test]
    fn local_install_tree_is_usable_when_present() {
        let local = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/mpv/usr/bin/mpv");
        if !local.is_file() {
            eprintln!("skipping: tools/mpv not installed");
            return;
        }
        let version = probe_version(&local);
        assert!(
            version.to_lowercase().contains("mpv"),
            "expected mpv version, got: {version}"
        );
    }

    /// End-to-end IPC check against a real (headless) mpv process.
    /// Run with: `cargo test mpv::tests::ipc_round_trip -- --ignored`
    #[test]
    #[ignore = "spawns a real mpv process and needs ffmpeg"]
    fn ipc_round_trip() {
        let binary = std::env::var("IPTV_MPV_BIN")
            .map(PathBuf::from)
            .ok()
            .filter(|p| p.is_file())
            .or_else(|| {
                let local = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tools/mpv/usr/bin/mpv");
                local.is_file().then_some(local)
            })
            .or_else(|| {
                ["/usr/bin/mpv", "/usr/local/bin/mpv"]
                    .into_iter()
                    .map(PathBuf::from)
                    .find(|p| p.is_file())
            })
            .expect("mpv not found");
        let dir = std::env::temp_dir().join(format!("iptv-mpv-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let socket = dir.join("test.sock");
        let log = dir.join("test.log");
        let sample = dir.join("sample.mp4");
        let status = Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=160x120:rate=10:duration=2",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=2",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-c:a",
                "aac",
                "-y",
            ])
            .arg(&sample)
            .status()
            .expect("ffmpeg should be installed");
        assert!(status.success());

        let mut cmd = build_mpv_command(
            &binary,
            &socket,
            &log,
            sample.to_str().unwrap(),
            Some("ipc test"),
            None,
            MpvOutput {
                headless: true,
                ..Default::default()
            },
        );
        let mut child = cmd.spawn().expect("failed to spawn mpv");

        for _ in 0..120 {
            if socket.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(socket.exists(), "mpv did not create its IPC socket");

        let reply = command_blocking(&socket, vec![json!("get_property"), json!("volume")])
            .expect("get_property volume failed");
        assert_eq!(reply.get("error").and_then(|v| v.as_str()), Some("success"));
        assert!(reply.get("data").and_then(|v| v.as_f64()).is_some());

        let _ = command_blocking(&socket, vec![json!("quit")]);
        let _ = child.wait();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
