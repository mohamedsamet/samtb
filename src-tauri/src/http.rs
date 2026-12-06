//! Shared HTTP client and retry helper.
//!
//! Both the IPTV JSON API (`api_get`) and the LiveOnSat scraper issue many
//! short GETs. Building a `reqwest::Client` per request throws away the
//! connection pool and TLS session, so this module owns one process-wide
//! client and a single retry loop that both callers configure.

use std::sync::LazyLock;
use std::time::Duration;

use reqwest::Client;

use crate::BROWSER_UA;

/// Statuses that IPTV CDNs and LiveOnSat's CDN emit for transient failures.
/// 461 is a non-standard code some IPTV proxies use for rate limiting.
const RETRYABLE_STATUSES: [u16; 5] = [429, 461, 502, 503, 504];

/// One client for the whole process, so every request reuses the same
/// connection pool. The builder only fails if the TLS backend cannot start,
/// which is reported to the caller instead of panicking.
static CLIENT: LazyLock<Result<Client, String>> = LazyLock::new(|| {
    Client::builder()
        .user_agent(BROWSER_UA)
        .timeout(Duration::from_secs(30))
        .connect_timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| format!("Failed to build HTTP client: {}", e))
});

fn client() -> crate::Result<&'static Client> {
    match &*CLIENT {
        Ok(client) => Ok(client),
        Err(error) => Err(error.clone().into()),
    }
}

/// How many times to retry a request and how long to wait between attempts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RetryPolicy {
    pub max_attempts: u32,
    /// Delay before the second attempt. Later attempts scale from it.
    pub initial_delay_ms: u64,
    /// Double the delay each time (`1s, 2s, 4s…`) instead of growing linearly
    /// (`750ms, 1.5s…`).
    pub exponential: bool,
}

impl RetryPolicy {
    pub(crate) const fn exponential(max_attempts: u32, initial_delay_ms: u64) -> Self {
        Self {
            max_attempts,
            initial_delay_ms,
            exponential: true,
        }
    }

    pub(crate) const fn linear(max_attempts: u32, initial_delay_ms: u64) -> Self {
        Self {
            max_attempts,
            initial_delay_ms,
            exponential: false,
        }
    }

    /// Delay before `attempt`. Attempts are 1-based: attempt 1 is the request
    /// that follows the first failure.
    fn delay(&self, attempt: u32) -> Duration {
        let factor = if self.exponential {
            1u64 << (attempt - 1)
        } else {
            u64::from(attempt)
        };
        Duration::from_millis(self.initial_delay_ms * factor)
    }
}

/// GET `url` and return the body as text, retrying transient network,
/// rate-limit and empty-body failures according to `retry`.
///
/// `timeout` overrides the client-wide 30 s cap for this request only. Bulk
/// catalog responses (every movie / every series) can be tens of megabytes on
/// large providers, so they pass a longer value; small calls pass `None`.
pub(crate) async fn get_text(
    url: &str,
    accept: &str,
    referer: Option<&str>,
    language: Option<&str>,
    retry: RetryPolicy,
    timeout: Option<Duration>,
) -> crate::Result<String> {
    let client = client()?;
    let shown_url = display_url(url);
    let mut last_error = format!("Request to {} failed", shown_url);

    for attempt in 0..retry.max_attempts {
        if attempt > 0 {
            tokio::time::sleep(retry.delay(attempt)).await;
        }

        let mut request = client.get(url).header("Accept", accept);
        if let Some(timeout) = timeout {
            request = request.timeout(timeout);
        }
        if let Some(referer) = referer {
            request = request.header("Referer", referer);
        }
        if let Some(language) = language {
            request = request.header("Accept-Language", language);
        }

        let response = match request.send().await {
            Ok(response) => response,
            Err(error) => {
                if error.is_builder() {
                    return Err(format!("Invalid request URL '{}': {}", shown_url, error).into());
                }
                last_error = format!("Network error: {} (url: {})", error, shown_url);
                continue;
            }
        };

        let status = response.status();
        if !status.is_success() {
            last_error = format!("Server returned HTTP {} for {}", status, shown_url);
            if RETRYABLE_STATUSES.contains(&status.as_u16()) {
                continue;
            }
            return Err(last_error.into());
        }

        let text = response
            .text()
            .await
            .map_err(|e| format!("Failed to read response from {}: {}", shown_url, e))?;
        if text.trim().is_empty() {
            last_error = format!("Server returned an empty response for {}", shown_url);
            continue;
        }
        return Ok(text);
    }

    Err(last_error.into())
}

/// URL without the query string, so credentials never end up in error
/// messages or logs.
pub(crate) fn display_url(url: &str) -> String {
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

/// Stream URLs carry the account credentials in the path
/// (`/live/<user>/<password>/<id>.<ext>`), so `display_url` is not enough.
/// Keep only the origin and the file extension for diagnostics.
pub(crate) fn display_stream_url(url: &str) -> String {
    let Ok(parsed) = url::Url::parse(url) else {
        return "<invalid url>".to_string();
    };
    let port = parsed.port().map(|p| format!(":{}", p)).unwrap_or_default();
    let extension = parsed
        .path()
        .rsplit_once('.')
        .map(|(_, extension)| format!("<redacted>.{}", extension))
        .unwrap_or_else(|| "<redacted>".to_string());
    format!(
        "{}://{}{}/{}",
        parsed.scheme(),
        parsed.host_str().unwrap_or(""),
        port,
        extension
    )
}

#[cfg(test)]
mod tests {
    use super::{display_stream_url, display_url, RetryPolicy};
    use std::time::Duration;

    #[test]
    fn display_url_drops_the_query_string() {
        assert_eq!(
            display_url("http://example.com:8080/live/u/p/1.ts?token=secret"),
            "http://example.com:8080/live/u/p/1.ts"
        );
        assert_eq!(display_url("not a url"), "not a url");
    }

    #[test]
    fn display_stream_url_redacts_credentials_in_the_path() {
        assert_eq!(
            display_stream_url("http://example.com:8080/live/alice/s3cret/1.ts"),
            "http://example.com:8080/<redacted>.ts"
        );
        assert_eq!(
            display_stream_url("https://example.com/movie/alice/s3cret/42.mkv"),
            "https://example.com/<redacted>.mkv"
        );
        assert_eq!(
            display_stream_url("http://example.com/live/alice/s3cret/1"),
            "http://example.com/<redacted>"
        );
        assert_eq!(display_stream_url("not a url"), "<invalid url>");
    }

    #[test]
    fn exponential_policy_backs_off_geometrically() {
        let policy = RetryPolicy::exponential(5, 1000);
        assert_eq!(policy.delay(1), Duration::from_millis(1000));
        assert_eq!(policy.delay(2), Duration::from_millis(2000));
        assert_eq!(policy.delay(3), Duration::from_millis(4000));
        assert_eq!(policy.delay(4), Duration::from_millis(8000));
    }

    #[test]
    fn linear_policy_backs_off_steadily() {
        let policy = RetryPolicy::linear(3, 750);
        assert_eq!(policy.delay(1), Duration::from_millis(750));
        assert_eq!(policy.delay(2), Duration::from_millis(1500));
    }
}
