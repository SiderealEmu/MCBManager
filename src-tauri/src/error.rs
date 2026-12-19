use serde::Serialize;
use std::fmt;

/// Error sent to the frontend: a stable machine `code` plus a human message.
#[derive(Debug, Clone, Serialize)]
pub struct AppError {
    pub code: String,
    pub message: String,
}

impl AppError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self { code: code.to_string(), message: message.into() }
    }
    pub fn msg(message: impl Into<String>) -> Self {
        Self::new("error", message)
    }
    pub fn not_configured() -> Self {
        Self::new("not_configured", "No server connection is configured yet.")
    }
    pub fn server_running() -> Self {
        Self::new(
            "server_running",
            "The server is running. Stop it before changing addons so files are not overwritten while in use.",
        )
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for AppError {}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        AppError::new("io", e.to_string())
    }
}

impl From<ssh2::Error> for AppError {
    fn from(e: ssh2::Error) -> Self {
        let code = match e.code() {
            ssh2::ErrorCode::Session(_) => "sftp_session",
            _ => "sftp",
        };
        AppError::new(code, e.message().to_string())
    }
}

impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        AppError::new("json", e.to_string())
    }
}

impl From<zip::result::ZipError> for AppError {
    fn from(e: zip::result::ZipError) -> Self {
        AppError::new("zip", e.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;
