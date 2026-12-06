//! ffprobe-based media inspection: duration and video/audio characteristics.
//!
//! Both probes shell out to `ffprobe`, so their blocking helpers run on the
//! blocking pool and never hold up the async workers.

use std::process::Command;
use tauri::command;
use tracing::{info, warn};

use crate::{http, Result, BROWSER_UA};

#[command]
pub async fn probe_media_duration(url: String) -> Result<f64> {
    // ffprobe can take up to its own timeout, so keep it off the async workers.
    tokio::task::spawn_blocking(move || probe_media_duration_blocking(&url))
        .await
        .map_err(|e| format!("ffprobe task failed: {}", e))?
}

#[tracing::instrument(skip_all, fields(url = %http::display_stream_url(url)))]
fn probe_media_duration_blocking(url: &str) -> Result<f64> {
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
            url,
        ])
        .output()
        .map_err(|e| format!("Failed to run ffprobe: {}", e))?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    text.parse::<f64>()
        .map_err(|_| format!("Could not determine media duration: {}", text).into())
}

/// Full description of the first video/audio streams of a live channel.
/// The frontend uses it to decide between native HLS, audio remux and a
/// full H.264 transcode. All strings are lowercased by the backend.
#[derive(serde::Serialize, Clone, Debug, Default)]
pub struct StreamInfo {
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

/// Empty probe values are logged as `-` so the summary line stays aligned.
fn or_dash(value: &str) -> &str {
    if value.is_empty() {
        "-"
    } else {
        value
    }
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
pub async fn probe_stream_info(url: String) -> Result<StreamInfo> {
    // ffprobe may block for the full `-rw_timeout`, so keep it off the async
    // workers.
    tokio::task::spawn_blocking(move || probe_stream_info_blocking(&url))
        .await
        .map_err(|e| format!("ffprobe task failed: {}", e))?
}

#[tracing::instrument(skip_all, fields(url = %http::display_stream_url(url)))]
fn probe_stream_info_blocking(url: &str) -> Result<StreamInfo> {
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
            url,
        ])
        .output()
        .map_err(|e| format!("Failed to run ffprobe: {}", e))?;

    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr).trim().to_string();
        warn!(
            error = %if err.is_empty() { "ffprobe error" } else { err.as_str() },
            "ffprobe could not probe the stream"
        );
        let message = if err.is_empty() {
            "ffprobe could not read the stream".to_string()
        } else {
            err
        };
        return Err(message.into());
    }

    let json: serde_json::Value = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("Invalid ffprobe JSON: {}", e))?;
    let info = parse_stream_info(&json);

    info!(
        has_video = info.has_video,
        video_codec = %if info.has_video { info.video_codec.as_str() } else { "none" },
        video_profile = %or_dash(&info.video_profile),
        width = info.width,
        height = info.height,
        pix_fmt = %or_dash(&info.pix_fmt),
        fps = %or_dash(&info.fps),
        color_transfer = %or_dash(&info.color_transfer),
        color_primaries = %or_dash(&info.color_primaries),
        has_audio = info.has_audio,
        audio_codec = %if info.has_audio { info.audio_codec.as_str() } else { "none" },
        audio_channels = info.audio_channels,
        audio_sample_rate = info.audio_sample_rate,
        "stream probed"
    );

    Ok(info)
}
