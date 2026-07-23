use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum AsepriteError {
    #[error("Aseprite input is truncated at byte {offset}: need {needed} more bytes")]
    Truncated { offset: usize, needed: usize },
    #[error("invalid Aseprite data at byte {offset}: {message}")]
    Invalid { offset: usize, message: String },
    #[error("unsupported Aseprite data at byte {offset}: {message}")]
    Unsupported { offset: usize, message: String },
    #[error("Aseprite allocation limit exceeded: {message}")]
    Limit { message: String },
    #[error("failed to read Aseprite input '{}': {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("invalid Aseprite import settings '{}': {message}", path.display())]
    Settings { path: PathBuf, message: String },
    #[error("Aseprite import failed: {0}")]
    Import(String),
}

impl AsepriteError {
    pub(crate) fn invalid(offset: usize, message: impl Into<String>) -> Self {
        Self::Invalid {
            offset,
            message: message.into(),
        }
    }

    pub(crate) fn unsupported(offset: usize, message: impl Into<String>) -> Self {
        Self::Unsupported {
            offset,
            message: message.into(),
        }
    }
}
