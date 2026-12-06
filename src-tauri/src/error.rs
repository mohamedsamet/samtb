//! Crate-wide error type.
//!
//! Internal functions return [`AppError`] so callers keep a typed, matchable
//! error (and, through `thiserror`/`#[from]`, the original source). Tauri
//! commands may also return it directly because it serializes as its
//! `Display` string, which is exactly what the frontend used to receive when
//! every command returned `Result<T, String>`.

use std::sync::PoisonError;

use thiserror::Error;

/// Internal result alias. Tauri commands can return this directly: [`AppError`]
/// implements `Serialize` as a plain string for the frontend.
pub(crate) type Result<T> = std::result::Result<T, AppError>;

#[derive(Debug, Error)]
pub(crate) enum AppError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("http error: {0}")]
    Http(#[from] reqwest::Error),

    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("invalid url: {0}")]
    Url(#[from] url::ParseError),

    /// Provider or scraping failure that has no more specific source.
    #[error("{0}")]
    Message(String),
}

impl AppError {
    /// Contextual error message. Keeps call sites terse while still going
    /// through the typed error type.
    pub(crate) fn msg(message: impl Into<String>) -> Self {
        Self::Message(message.into())
    }
}

impl From<String> for AppError {
    fn from(message: String) -> Self {
        Self::Message(message)
    }
}

impl From<&str> for AppError {
    fn from(message: &str) -> Self {
        Self::Message(message.to_string())
    }
}

impl<T> From<PoisonError<T>> for AppError {
    fn from(error: PoisonError<T>) -> Self {
        Self::Message(format!("lock poisoned: {}", error))
    }
}

/// Tauri serializes command errors, so expose the same human-readable string
/// the frontend received from the old `Result<T, String>` commands.
impl serde::Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(&self.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::AppError;

    #[test]
    fn contextual_messages_keep_their_text() {
        let error = AppError::from("server URL is empty");
        assert_eq!(error.to_string(), "server URL is empty");
    }

    #[test]
    fn sources_are_preserved() {
        let error = AppError::from(serde_json::from_str::<i32>("nope").unwrap_err());
        assert!(matches!(error, AppError::Json(_)));
        assert!(error.to_string().starts_with("json error:"));
    }

    #[test]
    fn serializes_as_a_plain_string_for_tauri() {
        let error = AppError::from("boom");
        assert_eq!(serde_json::to_string(&error).unwrap(), "\"boom\"");
    }
}
