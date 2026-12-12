#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

pub mod archive;
pub mod download;
mod download_transport;

#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error(transparent)]
    Interrupted(#[from] acacia_process_supervisor::ProcessRunError),
    #[error("archive URL must use HTTPS or explicitly allowed loopback HTTP")]
    InvalidUrl,
    #[error("download from {url} failed: {detail}")]
    Network { url: String, detail: String },
    #[error("download from {url} returned HTTP {status}")]
    HttpStatus { url: String, status: u16 },
    #[error("download exceeded the {limit_bytes}-byte limit")]
    DownloadTooLarge { limit_bytes: u64 },
    #[error("archive {algorithm} mismatch: expected {expected}, found {actual}")]
    ChecksumMismatch {
        algorithm: &'static str,
        expected: String,
        actual: String,
    },
    #[error("invalid archive: {0}")]
    Archive(String),
    #[error("could not allocate a unique temporary archive")]
    TemporaryArchive,
    #[error("{operation} at {path}: {source}")]
    Io {
        operation: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

impl DownloadError {
    fn io(operation: &'static str, path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::Io {
            operation,
            path: path.into(),
            source,
        }
    }
}

/// Caller deadline and cancellation shared by a download and its extraction.
#[derive(Clone, Debug)]
pub struct DownloadControl {
    description: &'static str,
    deadline: Option<Instant>,
    cancellation: Option<Arc<AtomicBool>>,
}

impl Default for DownloadControl {
    fn default() -> Self {
        Self::new("archive preparation", None, None)
    }
}

impl DownloadControl {
    pub fn new(description: &'static str, deadline: Option<Instant>, cancellation: Option<Arc<AtomicBool>>) -> Self {
        Self {
            description,
            deadline,
            cancellation,
        }
    }

    fn check(&self) -> Result<(), DownloadError> {
        acacia_process_supervisor::check_cancellation(self.description, self.deadline, &|| {
            self.cancellation
                .as_ref()
                .is_some_and(|flag| flag.load(Ordering::Acquire))
        })?;
        Ok(())
    }
}
