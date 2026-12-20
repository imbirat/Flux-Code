use serde::Serialize;
use std::fmt;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppError {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl AppError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            detail: None,
        }
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn io(err: std::io::Error) -> Self {
        Self::new("io", err.to_string()).with_detail(err.to_string())
    }

    pub fn db(err: rusqlite::Error) -> Self {
        tracing::error!("database error: {err}");
        Self::new("database", "Flux could not read its local database.").with_detail(err.to_string())
    }

    pub fn json(err: serde_json::Error) -> Self {
        Self::new("json", "Flux could not read a stored value.").with_detail(err.to_string())
    }

    pub fn net(err: reqwest::Error) -> Self {
        if err.is_timeout() {
            return Self::new("network-timeout", "The provider took too long to respond.");
        }
        if err.is_connect() {
            return Self::new("offline", "No connection to the provider.");
        }
        Self::new("network", "The provider request failed.").with_detail(err.to_string())
    }

    pub fn message(msg: impl Into<String>) -> Self {
        Self::new("error", msg)
    }

    pub fn denied(reason: Option<String>) -> Self {
        let mut error = Self::new("denied", "Permission denied.");
        if let Some(reason) = reason {
            error = error.with_detail(reason);
        }
        error
    }

    pub fn cancelled() -> Self {
        Self::new("cancelled", "Stopped.")
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for AppError {}

impl From<rusqlite::Error> for AppError {
    fn from(value: rusqlite::Error) -> Self {
        Self::db(value)
    }
}

impl From<std::io::Error> for AppError {
    fn from(value: std::io::Error) -> Self {
        Self::io(value)
    }
}

impl From<serde_json::Error> for AppError {
    fn from(value: serde_json::Error) -> Self {
        Self::json(value)
    }
}

impl From<reqwest::Error> for AppError {
    fn from(value: reqwest::Error) -> Self {
        Self::net(value)
    }
}

impl From<String> for AppError {
    fn from(value: String) -> Self {
        Self::message(value)
    }
}

impl From<&str> for AppError {
    fn from(value: &str) -> Self {
        Self::message(value)
    }
}

pub type AppResult<T> = Result<T, AppError>;
