//! IPTV provider configuration and `player_api.php` access.
//!
//! Every command that talks to the provider's JSON API lives here: URL
//! normalization, the shared request helper, and the thin per-action
//! wrappers. Keeping them together means the provider contract has one home.

use serde::de::DeserializeOwned;
use std::time::Duration;
use tauri::command;

use crate::api_types::*;
use crate::{http, Result};

/// Normalize a user-entered server URL: trim spaces, add a scheme when missing,
/// drop trailing slashes and make sure it is a valid http(s) URL.
pub(crate) fn normalize_base_url(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Server URL is empty. Enter something like http://example.com:8080".into());
    }

    let mut base = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("http://{}", trimmed)
    };
    base = base.trim_end_matches('/').to_string();
    if !base.contains("://") {
        return Err(format!("Server URL '{}' has no host", trimmed).into());
    }

    let parsed =
        url::Url::parse(&base).map_err(|e| format!("Invalid server URL '{}': {}", trimmed, e))?;

    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(format!(
            "Server URL must start with http:// or https:// (got '{}')",
            trimmed
        )
        .into());
    }
    if parsed.host_str().map(|h| h.is_empty()).unwrap_or(true) {
        return Err(format!("Server URL '{}' has no host", trimmed).into());
    }

    Ok(base)
}

/// Movies and series catalogs dwarf the category lists: a large provider can
/// return tens of megabytes for `/get_vod_streams` or `/get_series` with no
/// category filter. Downloading that legitimately takes longer than the shared
/// 30 s cap, so the VOD/series endpoints get a 60 s budget instead.
const BULK_CATALOG_TIMEOUT: Duration = Duration::from_secs(60);

/// Fetch JSON from the provider, reusing the process-wide HTTP client and
/// retrying rate-limit/transient proxy responses.
pub(crate) async fn api_get<T: DeserializeOwned>(url: &str) -> Result<T> {
    api_get_with_timeout(url, None).await
}

/// `api_get` with an optional per-request timeout override.
async fn api_get_with_timeout<T: DeserializeOwned>(
    url: &str,
    timeout: Option<Duration>,
) -> Result<T> {
    // Some IPTV servers require a Referer, so fall back to localhost when the
    // URL cannot be parsed rather than omitting the header entirely.
    let referer = url::Url::parse(url)
        .map(|u| u.origin().ascii_serialization())
        .unwrap_or_else(|_| "http://localhost/".to_string());

    let text = http::get_text(
        url,
        "application/json, text/plain, */*",
        Some(&referer),
        None,
        http::RetryPolicy::exponential(5, 1000),
        timeout,
    )
    .await?;

    serde_json::from_str::<T>(&text).map_err(|e| {
        format!(
            "Failed to parse response from {}: {}",
            http::display_url(url),
            e
        )
        .into()
    })
}

pub(crate) fn api_url(config: &ServerConfig, action: &str) -> Result<String> {
    let base = normalize_base_url(&config.url)?;
    let username = config.username.trim();
    if username.is_empty() || config.password.is_empty() {
        return Err("Username and password are required".into());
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
pub async fn test_connection(config: ServerConfig) -> Result<bool> {
    let url = api_url(&config, "get_live_categories")?;
    let _: serde_json::Value = api_get(&url).await?;
    Ok(true)
}

#[command]
pub async fn get_categories(config: ServerConfig) -> Result<Vec<Category>> {
    let url = api_url(&config, "get_live_categories")?;
    api_get(&url).await
}

#[command]
pub async fn get_vod_categories(config: ServerConfig) -> Result<Vec<Category>> {
    let url = api_url(&config, "get_vod_categories")?;
    api_get(&url).await
}

#[command]
pub async fn get_series_categories(config: ServerConfig) -> Result<Vec<Category>> {
    let url = api_url(&config, "get_series_categories")?;
    api_get(&url).await
}

#[command]
pub async fn get_streams(config: ServerConfig, category_id: String) -> Result<Vec<Stream>> {
    let url = format!(
        "{}&category_id={}",
        api_url(&config, "get_live_streams")?,
        urlencoding::encode(&category_id)
    );
    api_get(&url).await
}

/// Fetch all live streams at once (no category filter) - used for global search.
#[command]
pub async fn get_all_live_streams(config: ServerConfig) -> Result<Vec<Stream>> {
    let url = api_url(&config, "get_live_streams")?;
    api_get(&url).await
}

/// Fetch every movie at once. The provider accepts get_vod_streams without a
/// category filter, so global movie search needs a single API call.
#[command]
pub async fn get_all_vod_streams(config: ServerConfig) -> Result<Vec<VodStream>> {
    let url = api_url(&config, "get_vod_streams")?;
    api_get_with_timeout(&url, Some(BULK_CATALOG_TIMEOUT)).await
}

/// Fetch every series at once for global series search.
#[command]
pub async fn get_all_series_streams(config: ServerConfig) -> Result<Vec<SeriesStream>> {
    let url = api_url(&config, "get_series")?;
    api_get_with_timeout(&url, Some(BULK_CATALOG_TIMEOUT)).await
}

#[command]
pub async fn get_vod_streams(config: ServerConfig, category_id: String) -> Result<Vec<VodStream>> {
    let url = format!(
        "{}&category_id={}",
        api_url(&config, "get_vod_streams")?,
        urlencoding::encode(&category_id)
    );
    api_get_with_timeout(&url, Some(BULK_CATALOG_TIMEOUT)).await
}

#[command]
pub async fn get_series_streams(
    config: ServerConfig,
    category_id: String,
) -> Result<Vec<SeriesStream>> {
    let url = format!(
        "{}&category_id={}",
        api_url(&config, "get_series")?,
        urlencoding::encode(&category_id)
    );
    api_get_with_timeout(&url, Some(BULK_CATALOG_TIMEOUT)).await
}

#[command]
pub async fn get_series_info(config: ServerConfig, series_id: i32) -> Result<SeriesInfo> {
    let url = format!(
        "{}&series_id={}",
        api_url(&config, "get_series_info")?,
        series_id
    );
    let raw: RawSeriesInfo = api_get_with_timeout(&url, Some(BULK_CATALOG_TIMEOUT)).await?;
    Ok(raw.into_series_info())
}

#[command]
pub async fn get_stream_url(
    config: ServerConfig,
    stream_id: i32,
    extension: String,
) -> Result<String> {
    Ok(format!(
        "{}/live/{}/{}/{}.{}",
        normalize_base_url(&config.url)?,
        config.username.trim(),
        config.password,
        stream_id,
        extension
    ))
}

#[command]
pub async fn get_vod_url(
    config: ServerConfig,
    stream_id: i32,
    extension: String,
) -> Result<String> {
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
pub async fn get_series_url(
    config: ServerConfig,
    stream_id: i32,
    extension: String,
) -> Result<String> {
    Ok(format!(
        "{}/series/{}/{}/{}.{}",
        normalize_base_url(&config.url)?,
        config.username.trim(),
        config.password,
        stream_id,
        extension
    ))
}

#[cfg(test)]
mod tests {
    use super::normalize_base_url;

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
}
