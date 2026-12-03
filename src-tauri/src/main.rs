mod api_types;
mod catalog;
mod embed;
mod matcher;
mod mpv;
mod schedule;

use api_types::*;
use serde::de::DeserializeOwned;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{command, Manager};
use tauri_plugin_store::StoreExt;

type Result<T> = std::result::Result<T, String>;

pub(crate) const BROWSER_UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";

/// App version from the crate metadata, exposed to the UI.
#[tauri::command]
fn app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Local transcoding server state
struct TranscodeServer {
    handle: Option<std::thread::JoinHandle<()>>,
    stop: Arc<AtomicBool>,
}

/// Normalize a user-entered server URL: trim spaces, add a scheme when missing,
/// drop trailing slashes and make sure it is a valid http(s) URL.
pub(crate) fn normalize_base_url(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(
            "Server URL is empty. Enter something like http://example.com:8080".to_string(),
        );
    }

    let mut base = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("http://{}", trimmed)
    };
    base = base.trim_end_matches('/').to_string();
    if !base.contains("://") {
        return Err(format!("Server URL '{}' has no host", trimmed));
    }

    let parsed =
        url::Url::parse(&base).map_err(|e| format!("Invalid server URL '{}': {}", trimmed, e))?;

    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(format!(
            "Server URL must start with http:// or https:// (got '{}')",
            trimmed
        ));
    }
    if parsed.host_str().map(|h| h.is_empty()).unwrap_or(true) {
        return Err(format!("Server URL '{}' has no host", trimmed));
    }

    Ok(base)
}

/// URL without the query string, so credentials never end up in error messages.
fn display_url(url: &str) -> String {
    match url::Url::parse(url) {
        Ok(parsed) => {
            let port = parsed.port().map(|p| format!(":{}", p)).unwrap_or_default();
            format!(
                "{}://{}{}{}",
                parsed.scheme(),
                parsed.host_str().unwrap_or(""),
                port,
                parsed.path()
            )
        }
        Err(_) => url.to_string(),
    }
}

/// Shared HTTP helper: sets browser headers, checks status, parses JSON.
/// Retries a few times on rate-limit/transient proxy responses.
pub(crate) async fn api_get<T: DeserializeOwned>(url: &str) -> Result<T> {
    let client = reqwest::Client::builder()
        .user_agent(BROWSER_UA)
        .timeout(std::time::Duration::from_secs(30))
        .connect_timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {}", e))?;

    let referer = url::Url::parse(url)
        .ok()
        .map(|u| u.origin().ascii_serialization())
        .unwrap_or_else(|| "http://localhost/".to_string());

    let shown_url = display_url(url);
    let mut last_error = format!("Request to {} failed", shown_url);
    const MAX_ATTEMPTS: u32 = 5;

    for attempt in 0..MAX_ATTEMPTS {
        if attempt > 0 {
            // Exponential backoff: 1s, 2s, 4s, 8s
            let delay = 1000 * 2u64.pow(attempt - 1);
            tokio::time::sleep(std::time::Duration::from_millis(delay)).await;
        }

        let resp = match client
            .get(url)
            .header("Accept", "application/json, text/plain, */*")
            .header("Referer", &referer)
            .send()
            .await
        {
            Ok(resp) => resp,
            Err(e) => {
                if e.is_builder() {
                    return Err(format!("Invalid request URL '{}': {}", shown_url, e));
                }
                last_error = format!("Network error: {} (url: {})", e, shown_url);
                if (e.is_timeout() || e.is_connect()) && attempt + 1 < MAX_ATTEMPTS {
                    continue;
                }
                return Err(last_error);
            }
        };

        let status = resp.status();
        if status.is_success() {
            let text = resp
                .text()
                .await
                .map_err(|e| format!("Failed to read response from {}: {}", shown_url, e))?;
            if text.trim().is_empty() {
                return Err(format!(
                    "Server returned an empty response for {}",
                    shown_url
                ));
            }
            return serde_json::from_str::<T>(&text)
                .map_err(|e| format!("Failed to parse response from {}: {}", shown_url, e));
        }

        // 461 is used by some IPTV CDN proxies to signal rate limiting.
        let code = status.as_u16();
        last_error = format!("Server returned HTTP {} for {}", status, shown_url);
        if matches!(code, 429 | 461 | 502 | 503 | 504) && attempt + 1 < MAX_ATTEMPTS {
            continue;
        }
        return Err(last_error);
    }

    Err(last_error)
}

pub(crate) fn api_url(config: &ServerConfig, action: &str) -> Result<String> {
    let base = normalize_base_url(&config.url)?;
    let username = config.username.trim();
    if username.is_empty() || config.password.is_empty() {
        return Err("Username and password are required".to_string());
    }

    Ok(format!(
        "{}/player_api.php?username={}&password={}&action={}",
        base,
        urlencoding::encode(username),
        urlencoding::encode(&config.password),
        action
    ))
}

#[command]
async fn save_server_config(config: ServerConfig, app: tauri::AppHandle) -> Result<()> {
    let mut config = config;
    config.url = normalize_base_url(&config.url)?;
    config.username = config.username.trim().to_string();

    let store = app.store("config.json").map_err(|e| e.to_string())?;
    store.set(
        "server",
        serde_json::to_value(config).map_err(|e| e.to_string())?,
    );
    store.save().map_err(|e| e.to_string())?;
    Ok(())
}

#[command]
async fn load_server_config(app: tauri::AppHandle) -> Result<Option<ServerConfig>> {
    let store = app.store("config.json").map_err(|e| e.to_string())?;
    if let Some(value) = store.get("server") {
        let config: ServerConfig =
            serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
        // Treat an incomplete config as "not configured" so the UI opens the
        // settings modal instead of trying to request an invalid URL.
        if config.url.trim().is_empty()
            || config.username.trim().is_empty()
            || config.password.is_empty()
        {
            Ok(None)
        } else {
            Ok(Some(config))
        }
    } else {
        Ok(None)
    }
}

/// Refresh the full catalog once per day and return the added/dropped diff.
/// `force` re-fetches even when today's refresh already succeeded.
#[command]
async fn refresh_catalog(
    config: ServerConfig,
    force: bool,
    app: tauri::AppHandle,
) -> Result<catalog::DataDiffReport> {
    catalog::refresh_catalog(&config, &app, force).await
}

/// Persisted diff reports and snapshot totals for the Data Changes view.
#[command]
async fn load_catalog_data(app: tauri::AppHandle) -> Result<catalog::CatalogView> {
    catalog::load_catalog_data(&app)
}

/// Today's football fixtures (league, teams, kick-off), scraped from LiveOnSat.
#[command]
async fn get_today_football() -> Result<schedule::Schedule> {
    schedule::fetch_schedule(schedule::FOOTBALL_URL).await
}

/// NBA fixtures, scraped from LiveOnSat. The page covers several weeks; the UI
/// keeps today and tomorrow in the viewer's timezone.
#[command]
async fn get_nba_schedule() -> Result<schedule::Schedule> {
    schedule::fetch_schedule(schedule::NBA_URL).await
}

#[command]
async fn load_favorites(app: tauri::AppHandle) -> Result<Vec<Favorite>> {
    let store = app.store("favorites.json").map_err(|e| e.to_string())?;
    if let Some(value) = store.get("favorites") {
        serde_json::from_value(value.clone())
            .map_err(|e| format!("Failed to parse favorites: {}", e))
    } else {
        Ok(Vec::new())
    }
}

#[command]
async fn save_favorites(favorites: Vec<Favorite>, app: tauri::AppHandle) -> Result<()> {
    let store = app.store("favorites.json").map_err(|e| e.to_string())?;
    store.set(
        "favorites",
        serde_json::to_value(favorites).map_err(|e| e.to_string())?,
    );
    store.save().map_err(|e| e.to_string())?;
    Ok(())
}

// Generic named channel lists (e.g. "nba"). Each list lives in its own
// store file so it can be managed independently from the main favorites.
#[command]
async fn load_channel_list(name: String, app: tauri::AppHandle) -> Result<Vec<Favorite>> {
    let store = app
        .store(format!("{}.json", name))
        .map_err(|e| e.to_string())?;
    if let Some(value) = store.get("channels") {
        serde_json::from_value(value.clone())
            .map_err(|e| format!("Failed to parse channel list: {}", e))
    } else {
        Ok(Vec::new())
    }
}

#[command]
async fn save_channel_list(
    name: String,
    channels: Vec<Favorite>,
    app: tauri::AppHandle,
) -> Result<()> {
    let store = app
        .store(format!("{}.json", name))
        .map_err(|e| e.to_string())?;
    store.set(
        "channels",
        serde_json::to_value(channels).map_err(|e| e.to_string())?,
    );
    store.save().map_err(|e| e.to_string())?;
    Ok(())
}

#[command]
async fn test_connection(config: ServerConfig) -> Result<bool> {
    let url = api_url(&config, "get_live_categories")?;
    let _: serde_json::Value = api_get(&url).await?;
    Ok(true)
}

#[command]
async fn get_categories(config: ServerConfig) -> Result<Vec<Category>> {
    let url = api_url(&config, "get_live_categories")?;
    api_get(&url).await
}

#[command]
async fn get_vod_categories(config: ServerConfig) -> Result<Vec<Category>> {
    let url = api_url(&config, "get_vod_categories")?;
    api_get(&url).await
}

#[command]
async fn get_series_categories(config: ServerConfig) -> Result<Vec<Category>> {
    let url = api_url(&config, "get_series_categories")?;
    api_get(&url).await
}

#[command]
async fn get_streams(config: ServerConfig, category_id: String) -> Result<Vec<Stream>> {
    let url = format!(
        "{}&category_id={}",
        api_url(&config, "get_live_streams")?,
        urlencoding::encode(&category_id)
    );
    api_get(&url).await
}

/// Fetch all live streams at once (no category filter) - used for global search.
#[command]
async fn get_all_live_streams(config: ServerConfig) -> Result<Vec<Stream>> {
    let url = api_url(&config, "get_live_streams")?;
    api_get(&url).await
}

/// Fetch every movie at once. The provider accepts get_vod_streams without a
/// category filter, so global movie search needs a single API call.
#[command]
async fn get_all_vod_streams(config: ServerConfig) -> Result<Vec<VodStream>> {
    let url = api_url(&config, "get_vod_streams")?;
    api_get(&url).await
}

/// Fetch every series at once for global series search.
#[command]
async fn get_all_series_streams(config: ServerConfig) -> Result<Vec<SeriesStream>> {
    let url = api_url(&config, "get_series")?;
    api_get(&url).await
}

#[command]
async fn get_vod_streams(config: ServerConfig, category_id: String) -> Result<Vec<VodStream>> {
    let url = format!(
        "{}&category_id={}",
        api_url(&config, "get_vod_streams")?,
        urlencoding::encode(&category_id)
    );
    api_get(&url).await
}

#[command]
async fn get_series_streams(
    config: ServerConfig,
    category_id: String,
) -> Result<Vec<SeriesStream>> {
    let url = format!(
        "{}&category_id={}",
        api_url(&config, "get_series")?,
        urlencoding::encode(&category_id)
    );
    api_get(&url).await
}

#[command]
async fn get_series_info(config: ServerConfig, series_id: i32) -> Result<SeriesInfo> {
    let url = format!(
        "{}&series_id={}",
        api_url(&config, "get_series_info")?,
        series_id
    );
    let raw: RawSeriesInfo = api_get(&url).await?;
    Ok(raw.into_series_info())
}

#[command]
async fn get_stream_url(config: ServerConfig, stream_id: i32, extension: String) -> Result<String> {
    Ok(format!(
        "{}/live/{}/{}/{}.{}",
        normalize_base_url(&config.url)?,
        config.username.trim(),
        config.password,
        stream_id,
        extension
    ))
}

/// Quick health check for live streams. Returns only stream IDs that respond
/// with HTTP 2xx/3xx to a GET request (with Range header for minimal data)
/// within a short timeout. Filters out broken/offline channels before the UI shows them.
#[command]
async fn check_streams_health(config: ServerConfig, stream_ids: Vec<i32>) -> Result<Vec<i32>> {
    let base = normalize_base_url(&config.url)?;
    let user = config.username.trim();
    let pass = config.password.trim();
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(3))
        .redirect(reqwest::redirect::Policy::limited(2))
        .build()
        .map_err(|e| format!("HTTP client build failed: {}", e))?;

    let mut healthy = Vec::new();
    for id in stream_ids {
        let url = format!("{}/live/{}/{}/{}.m3u8", base, user, pass, id);
        // Use GET with Range to fetch only the first 1KB - more compatible than HEAD
        match client
            .get(&url)
            .header("Range", "bytes=0-1023")
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() || resp.status().is_redirection() => {
                healthy.push(id);
            }
            Ok(_) => {
                // Non-success status (4xx, 5xx): skip
            }
            Err(_) => {
                // Timeout or network error: skip
            }
        }
    }
    Ok(healthy)
}

#[command]
async fn get_vod_url(config: ServerConfig, stream_id: i32, extension: String) -> Result<String> {
    Ok(format!(
        "{}/movie/{}/{}/{}.{}",
        normalize_base_url(&config.url)?,
        config.username.trim(),
        config.password,
        stream_id,
        extension
    ))
}

#[command]
async fn get_series_url(config: ServerConfig, stream_id: i32, extension: String) -> Result<String> {
    Ok(format!(
        "{}/series/{}/{}/{}.{}",
        normalize_base_url(&config.url)?,
        config.username.trim(),
        config.password,
        stream_id,
        extension
    ))
}

#[command]
async fn probe_media_duration(url: String) -> Result<f64> {
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-user_agent",
            BROWSER_UA,
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
            &url,
        ])
        .output()
        .map_err(|e| format!("Failed to run ffprobe: {}", e))?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    text.parse::<f64>()
        .map_err(|_| format!("Could not determine media duration: {}", text))
}

/// Full description of the first video/audio streams of a live channel.
/// The frontend uses it to decide between native HLS, audio remux and a
/// full H.264 transcode. All strings are lowercased by the backend.
#[derive(serde::Serialize, Clone, Debug, Default)]
struct StreamInfo {
    has_video: bool,
    has_audio: bool,
    video_codec: String,
    video_profile: String,
    width: u32,
    height: u32,
    pix_fmt: String,
    fps: String,
    color_transfer: String,
    color_primaries: String,
    audio_codec: String,
    audio_profile: String,
    audio_channels: u32,
    audio_sample_rate: u32,
}

fn json_str(value: &serde_json::Value, key: &str) -> String {
    value
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_lowercase()
}

fn json_u32(value: &serde_json::Value, key: &str) -> u32 {
    value
        .get(key)
        .and_then(|v| {
            v.as_u64()
                .map(|n| n as u32)
                .or_else(|| v.as_str().and_then(|s| s.parse::<u32>().ok()))
        })
        .unwrap_or(0)
}

/// Map ffprobe JSON to `StreamInfo` (first video and first audio stream).
fn parse_stream_info(json: &serde_json::Value) -> StreamInfo {
    let empty = Vec::new();
    let streams = json
        .get("streams")
        .and_then(|s| s.as_array())
        .unwrap_or(&empty);

    let mut info = StreamInfo::default();
    if let Some(v) = streams
        .iter()
        .find(|s| json_str(s, "codec_type") == "video")
    {
        info.has_video = true;
        info.video_codec = json_str(v, "codec_name");
        info.video_profile = json_str(v, "profile");
        info.width = json_u32(v, "width");
        info.height = json_u32(v, "height");
        info.pix_fmt = json_str(v, "pix_fmt");
        info.fps = json_str(v, "r_frame_rate");
        info.color_transfer = json_str(v, "color_transfer");
        info.color_primaries = json_str(v, "color_primaries");
    }
    if let Some(a) = streams
        .iter()
        .find(|s| json_str(s, "codec_type") == "audio")
    {
        info.has_audio = true;
        info.audio_codec = json_str(a, "codec_name");
        info.audio_profile = json_str(a, "profile");
        info.audio_channels = json_u32(a, "channels");
        info.audio_sample_rate = json_u32(a, "sample_rate");
    }
    info
}

/// Probe a stream with ffprobe and return video + audio characteristics.
/// Logs the result so unsupported codecs are visible in the terminal.
#[command]
async fn probe_stream_info(url: String) -> Result<StreamInfo> {
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-user_agent",
            BROWSER_UA,
            "-rw_timeout",
            "20000000",
            "-show_streams",
            "-show_format",
            "-of",
            "json",
            &url,
        ])
        .output()
        .map_err(|e| format!("Failed to run ffprobe: {}", e))?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        eprintln!(
            "[codec] probe failed for {}: {}",
            display_url(&url),
            if err.is_empty() {
                "ffprobe error"
            } else {
                &err
            }
        );
        return Err(if err.is_empty() {
            "ffprobe could not read the stream".to_string()
        } else {
            err
        });
    }

    let json: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("Invalid ffprobe JSON: {}", e))?;
    let info = parse_stream_info(&json);

    eprintln!(
        "[codec] {} video={} profile={} {}x{} {} fps={} hdr={}/{} audio={} ch={} rate={}",
        display_url(&url),
        if info.has_video {
            &info.video_codec
        } else {
            "none"
        },
        if info.video_profile.is_empty() {
            "-"
        } else {
            &info.video_profile
        },
        info.width,
        info.height,
        if info.pix_fmt.is_empty() {
            "-"
        } else {
            &info.pix_fmt
        },
        if info.fps.is_empty() { "-" } else { &info.fps },
        if info.color_transfer.is_empty() {
            "-"
        } else {
            &info.color_transfer
        },
        if info.color_primaries.is_empty() {
            "-"
        } else {
            &info.color_primaries
        },
        if info.has_audio {
            &info.audio_codec
        } else {
            "none"
        },
        info.audio_channels,
        info.audio_sample_rate
    );

    Ok(info)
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
async fn get_transcode_url(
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
        eprintln!("[codec] proxy requested: {}", reason);
    }
    start_transcode_server(url, options, app).await
}

async fn start_transcode_server(
    url: String,
    options: TranscodeOptions,
    app: tauri::AppHandle,
) -> Result<String> {
    eprintln!(
        "[transcode] mode={} max_height={} hdr_tonemap={} url={}",
        if options.transcode_video {
            "video"
        } else {
            "remux"
        },
        options.max_height,
        options.hdr_tonemap,
        display_url(&url)
    );

    // Find a free port
    let listener = std::net::TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("Failed to bind local port: {}", e))?;
    let port = listener.local_addr().unwrap().port();
    drop(listener);

    let state: tauri::State<'_, Arc<Mutex<Option<TranscodeServer>>>> = app.state();
    let mut guard = state.lock().unwrap();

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
                eprintln!("Transcode server bind error: {}", e);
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
                    eprintln!("Accept error: {}", e);
                    break;
                }
            }
        }
    });

    *guard = Some(TranscodeServer {
        handle: Some(handle),
        stop,
    });

    Ok(format!("http://127.0.0.1:{}/stream", port))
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

    let mut stdout = child.stdout.take().unwrap();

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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(Arc::new(Mutex::new(None::<TranscodeServer>)))
        .manage(mpv::MpvState::default())
        .manage(catalog::RefreshLock(tokio::sync::Mutex::new(())))
        .manage(matcher::MatcherCache::default())
        .setup(|app| {
            // Wait a minute before the first check so it does not compete with
            // the burst of requests the UI makes while loading; check hourly
            // thereafter. The backend itself only fetches once per UTC day.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let start = tokio::time::Instant::now() + std::time::Duration::from_secs(60);
                let mut ticker =
                    tokio::time::interval_at(start, std::time::Duration::from_secs(3600));
                loop {
                    ticker.tick().await;
                    let config = match load_server_config(handle.clone()).await {
                        Ok(Some(config)) => config,
                        _ => continue,
                    };
                    if let Err(e) = catalog::refresh_catalog(&config, &handle, false).await {
                        eprintln!("[catalog] scheduled refresh failed: {e}");
                    }
                }
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_version,
            save_server_config,
            load_server_config,
            refresh_catalog,
            load_catalog_data,
            get_today_football,
            get_nba_schedule,
            matcher::set_matcher_streams,
            matcher::match_fixture_channels,
            load_favorites,
            save_favorites,
            load_channel_list,
            save_channel_list,
            probe_media_duration,
            probe_stream_info,
            test_connection,
            get_categories,
            get_vod_categories,
            get_series_categories,
            get_streams,
            get_all_live_streams,
            get_all_vod_streams,
            get_all_series_streams,
            get_vod_streams,
            get_series_streams,
            get_series_info,
            get_stream_url,
            get_vod_url,
            get_series_url,
            get_transcode_url,
            check_streams_health,
            mpv::mpv_available,
            mpv::mpv_start,
            mpv::mpv_stop,
            mpv::mpv_command,
            mpv::mpv_get_property,
            mpv::mpv_set_property,
            embed::embed_prepare,
            embed::embed_reposition,
            embed::embed_hide,
            embed::embed_fullscreen
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app_handle, event| {
        // Make sure the external mpv process never outlives the app.
        if matches!(
            event,
            tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit
        ) {
            if let Some(state) = app_handle.try_state::<mpv::MpvState>() {
                if let Ok(mut guard) = state.lock() {
                    mpv::stop_for_exit(&mut guard);
                }
            }
        }
    });
}

fn main() {
    run();
}

#[cfg(test)]
mod tests {
    use super::{normalize_base_url, parse_seek_time};

    #[test]
    fn adds_missing_scheme() {
        assert_eq!(
            normalize_base_url("zertytv.ink").unwrap(),
            "http://zertytv.ink"
        );
        assert_eq!(
            normalize_base_url("example.com:8080").unwrap(),
            "http://example.com:8080"
        );
    }

    #[test]
    fn trims_and_removes_trailing_slashes() {
        assert_eq!(
            normalize_base_url("  http://zertytv.ink///  ").unwrap(),
            "http://zertytv.ink"
        );
    }

    #[test]
    fn keeps_https_and_port() {
        assert_eq!(
            normalize_base_url("https://example.com:8443/").unwrap(),
            "https://example.com:8443"
        );
    }

    #[test]
    fn rejects_empty_and_invalid_urls() {
        assert!(normalize_base_url("   ").is_err());
        assert!(normalize_base_url("ftp://example.com").is_err());
        assert!(normalize_base_url("http://").is_err());
    }

    #[test]
    fn parses_seek_time_from_request() {
        assert_eq!(parse_seek_time("GET /stream?t=123.45 HTTP/1.1"), 123.45);
        assert_eq!(parse_seek_time("GET /stream HTTP/1.1"), 0.0);
        assert_eq!(parse_seek_time("GET /stream?x=1&t=60.5 HTTP/1.1"), 60.5);
        assert_eq!(parse_seek_time("GET /stream?t=-5 HTTP/1.1"), 0.0);
    }
}
