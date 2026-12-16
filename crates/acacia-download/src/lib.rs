#![forbid(unsafe_code)]

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

pub mod archive;
pub mod download;
mod download_transport;

/// Why a downloaded archive could not be validated or extracted.
#[derive(Debug, thiserror::Error)]
pub enum ArchiveError {
    #[error("{0}")]
    Tar(#[source] std::io::Error),
    #[error("{0}")]
    Zip(#[source] zip::result::ZipError),
    #[error("archive root entry must be a directory")]
    RootEntryNotDirectory,
    #[error("unsupported {} entry type at {}", format.label(), path.display())]
    UnsupportedEntryType {
        format: archive::ArchiveFormat,
        path: PathBuf,
    },
    #[error("unsafe zip entry path {name}")]
    UnsafeZipEntryPath { name: String },
    #[error("archive path is not a confined relative path: {}", path.display())]
    UnconfinedEntryPath { path: PathBuf },
    #[error("archive path has no parent: {}", path.display())]
    EntryPathWithoutParent { path: PathBuf },
    #[error("could not read archive entry {}: {source}", path.display())]
    ReadEntry {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("expanded exceeds {limit_bytes} bytes")]
    ExpandedTooLarge { limit_bytes: u64 },
}

#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error(transparent)]
    Interrupted(#[from] acacia_process_supervisor::ProcessRunError),
    #[error("archive URL must use HTTPS or explicitly allowed loopback HTTP")]
    InvalidUrl,
    #[error("download from {url} failed: {source}")]
    Network {
        url: String,
        #[source]
        source: ureq::Error,
    },
    #[error("download from {url} failed: unexpected content encoding {encoding}")]
    UnexpectedContentEncoding { url: String, encoding: String },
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
    Archive(#[from] ArchiveError),
    #[error("could not allocate a unique temporary archive")]
    TemporaryArchive,
    #[error("{operation} at {path}: {source}")]
    IO {
        operation: &'static str,
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

impl DownloadError {
    fn io(operation: &'static str, path: impl Into<PathBuf>, source: std::io::Error) -> Self {
        Self::IO {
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
