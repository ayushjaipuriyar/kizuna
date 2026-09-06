use thiserror::Error;

pub type HotspotResult<T> = Result<T, HotspotError>;

#[derive(Error, Debug)]
pub enum HotspotError {
    #[error("Platform not supported for hotspot: {0}")]
    UnsupportedPlatform(String),

    #[error("Hotspot not available: {0}")]
    NotAvailable(String),

    #[error("Permission denied: {0}")]
    PermissionDenied(String),

    #[error("Already enabled: {0}")]
    AlreadyEnabled(String),

    #[error("Already disabled")]
    AlreadyDisabled,

    #[error("Failed to enable hotspot: {0}")]
    EnableFailed(String),

    #[error("Failed to disable hotspot: {0}")]
    DisableFailed(String),

    #[error("Failed to get status: {0}")]
    StatusFailed(String),

    #[error("Security error: {0}")]
    Security(String),

    #[error("Remote error: {0}")]
    Remote(String),

    #[error("IO error: {0}")]
    Io(String),

    #[error("Internal error: {0}")]
    Internal(String),
}

impl From<std::io::Error> for HotspotError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.to_string())
    }
}
