use serde::{Serialize, Serializer};

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("Windows: {0}")]
    Windows(#[from] windows::core::Error),
    #[error("Storage: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("Settings: {0}")]
    Json(#[from] serde_json::Error),
    #[error("Clipboard: {0}")]
    Clipboard(#[from] arboard::Error),
    #[error("WMI: {0}")]
    Wmi(#[from] wmi::WMIError),
    #[error(transparent)]
    Tauri(#[from] tauri::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Message(String),
}

impl Error {
    pub fn msg(text: impl Into<String>) -> Self {
        Self::Message(text.into())
    }
}

/// Commands report errors to the interface as plain text.
impl Serialize for Error {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}
