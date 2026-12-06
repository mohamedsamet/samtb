//! Local ffmpeg HTTP proxy.
//!
//! When a channel's codec is not playable natively by WebKitGTK, the frontend
//! opens a local `http://127.0.0.1:<port>/stream` URL that remuxes or
//! transcodes the provider stream to fragmented MP4 on the fly.

use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{command, Manager};
use tracing::{error, info};

use crate::{http, AppError, Result, BROWSER_UA};

/// Local transcoding server state.
pub(crate) struct TranscodeServer {
    handle: Option<std::thread::JoinHandle<()>>,
    stop: Arc<AtomicBool>,
}

/// Options for the local ffmpeg proxy.
#[derive(Clone, Copy, Debug)]
struct TranscodeOptions {
    /// Re-encode video to H.264. When false the video is copied and only the
    /// audio is converted to AAC (cheap remux).
    transcode_video: bool,
    /// Maximum output height; SD channels are never upscaled.
    max_height: u32,
    /// Apply an HDR (PQ/HLG) to SDR tone-mapping chain before scaling.
    hdr_tonemap: bool,
}

impl Default for TranscodeOptions {
    fn default() -> Self {
        Self {
            transcode_video: false,
            max_height: 720,
            hdr_tonemap: false,
        }
    }
}

#[command]
pub async fn get_transcode_url(
    url: String,
    transcode_video: Option<bool>,
    max_height: Option<u32>,
    hdr_tonemap: Option<bool>,
    reason: Option<String>,
    app: tauri::AppHandle,
) -> Result<String> {
    let options = TranscodeOptions {
        transcode_video: transcode_video.unwrap_or(false),
        max_height: max_height.unwrap_or(720).clamp(240, 2160),
        hdr_tonemap: hdr_tonemap.unwrap_or(false),
    };
    if let Some(reason) = reason.as_deref() {
        info!(reason = %reason, "proxy requested");
    }
    start_transcode_server(url, options, app).await
}

async fn start_transcode_server(
    url: String,
    options: TranscodeOptions,
    app: tauri::AppHandle,
) -> Result<String> {
    info!(
        mode = if options.transcode_video {
            "video"
        } else {
            "remux"
        },
        max_height = options.max_height,
        hdr_tonemap = options.hdr_tonemap,
        url = %http::display_stream_url(&url),
        "starting transcode server"
    );

    // Find a free port
    let listener = std::net::TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Failed to bind local port: {}", e))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Failed to read local port: {}", e))?
        .port();
    drop(listener);

    let state = app
        .state::<Arc<Mutex<Option<TranscodeServer>>>>()
        .inner()
        .clone();

    // Joining the previous accept loop and spawning the replacement thread are
    // blocking, so run them off the async runtime.
    tokio::task::spawn_blocking(move || {
        let mut guard = state
            .lock()
            .map_err(|_| "transcode server lock poisoned".to_string())?;

        // Stop any existing server. The accept loop polls a stop flag so join()
        // cannot block forever on a connection that never arrives.
        if let Some(server) = guard.take() {
            server.stop.store(true, Ordering::SeqCst);
            if let Some(handle) = server.handle {
                let _ = handle.join();
            }
        }

        let url_clone = url.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let stop_clone = stop.clone();
        let handle = std::thread::spawn(move || {
            use std::io::ErrorKind;
            use std::net::TcpListener;
            use std::thread;
            use std::time::Duration;

            let listener = match TcpListener::bind(format!("127.0.0.1:{}", port)) {
                Ok(l) => l,
                Err(e) => {
                    error!(error = %e, "transcode server bind error");
                    return;
                }
            };
            let _ = listener.set_nonblocking(true);

            while !stop_clone.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let url = url_clone.clone();
                        thread::spawn(move || {
                            handle_client(&mut stream, &url, options);
                        });
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(50));
                    }
                    Err(e) => {
                        error!(error = %e, "transcode accept error");
                        break;
                    }
                }
            }
        });

        *guard = Some(TranscodeServer {
            handle: Some(handle),
            stop,
        });

        Ok::<String, AppError>(format!("http://127.0.0.1:{}/stream", port))
    })
    .await
    .map_err(|e| format!("transcode task failed: {}", e))?
}

fn handle_client(stream: &mut std::net::TcpStream, url: &str, options: TranscodeOptions) {
    use std::io::{Read, Write};

    // Read request headers
    let mut buf = [0u8; 8192];
    let n = match stream.read(&mut buf) {
        Ok(n) => n,
        Err(_) => return,
    };
    let request = String::from_utf8_lossy(&buf[..n]);

    // Time-based seek: the browser requests /stream?t=<seconds>.
    // Byte-range seeking is not meaningful for an on-the-fly fragmented MP4,
    // so the frontend drives seeking by reopening the stream at a time offset.
    let seek_secs = parse_seek_time(&request);

    // Build ffmpeg command
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-v", "warning", "-user_agent", BROWSER_UA]);

    if seek_secs > 0.5 {
        // Seek before the input for fast keyframe-aligned seeking.
        cmd.args(["-ss", &format!("{:.3}", seek_secs)]);
    }

    cmd.arg("-i").arg(url);

    if options.transcode_video {
        // WebKitGTK cannot decode MPEG-2 (common on SD channels), MPEG-4
        // Part 2, VC-1, and its HEVC decoder is unreliable on 1080p50 sports
        // streams. Convert those to H.264 with AAC audio. Never upscale: SD
        // channels stay at their native height so transcoding stays cheap.
        let mut filters: Vec<String> = Vec::new();
        if options.hdr_tonemap {
            // PQ/HLG -> SDR (BT.709). Only used when the probe reports a real
            // HDR transfer function, so SDR channels keep the cheap path.
            filters.push("zscale=t=linear:npl=100".to_string());
            filters.push("format=gbrpf32le".to_string());
            filters.push("zscale=p=bt709".to_string());
            filters.push("tonemap=hable:desat=0".to_string());
            filters.push("zscale=t=bt709:m=bt709:r=tv".to_string());
            filters.push("format=yuv420p".to_string());
        }
        filters.push(format!("scale=-2:'min({},ih)'", options.max_height));
        filters.push("fps=25".to_string());
        let filter = filters.join(",");
        cmd.args([
            "-vf",
            &filter,
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-tune",
            "zerolatency",
            "-profile:v",
            "main",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "128k",
            "-ac",
            "2",
            "-movflags",
            "frag_keyframe+empty_moov+default_base_moof",
            "-f",
            "mp4",
            "pipe:1",
        ]);
    } else {
        // Cheap remux: keep the (H.264) video untouched and only normalise the
        // audio track to AAC, which WebKitGTK always decodes.
        cmd.args([
            "-c:v",
            "copy",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-ac",
            "2",
            "-movflags",
            "frag_keyframe+empty_moov+default_base_moof",
            "-f",
            "mp4",
            "pipe:1",
        ]);
    }
    cmd.stdin(Stdio::null());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::null());

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(_) => return,
    };

    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill();
        return;
    };

    // This is a fresh stream starting at the requested time, not a byte range.
    let response_headers = "HTTP/1.1 200 OK\r\nContent-Type: video/mp4\r\nAccess-Control-Allow-Origin: *\r\nConnection: close\r\n\r\n";

    if stream.write_all(response_headers.as_bytes()).is_err() {
        let _ = child.kill();
        return;
    }

    let mut buffer = [0u8; 65536];

    loop {
        match stdout.read(&mut buffer) {
            Ok(0) => break, // EOF
            Ok(n) => {
                if stream.write_all(&buffer[..n]).is_err() {
                    break;
                }
            }
            Err(_) => break,
        }
    }

    let _ = child.kill();
    let _ = child.wait();
}

// Extract the time offset from a request line like "GET /stream?t=123.45 HTTP/1.1".
fn parse_seek_time(request: &str) -> f64 {
    let path = request.split_whitespace().nth(1).unwrap_or("");
    if let Some(query) = path.split('?').nth(1) {
        for pair in query.split('&') {
            if let Some(value) = pair.strip_prefix("t=") {
                return value.parse::<f64>().unwrap_or(0.0).max(0.0);
            }
        }
    }
    0.0
}

#[cfg(test)]
mod tests {
    use super::parse_seek_time;

    #[test]
    fn parses_seek_time_from_request() {
        assert_eq!(parse_seek_time("GET /stream?t=123.45 HTTP/1.1"), 123.45);
        assert_eq!(parse_seek_time("GET /stream HTTP/1.1"), 0.0);
        assert_eq!(parse_seek_time("GET /stream?x=1&t=60.5 HTTP/1.1"), 60.5);
        assert_eq!(parse_seek_time("GET /stream?t=-5 HTTP/1.1"), 0.0);
    }
}
