//! Where a clip's compressed bytes come from.
//!
//! Decoders read ranges from shared sources. The normal asset loader owns a
//! complete in-memory copy of the compressed clip, including archive-loaded
//! clips; it does not yet pass archive ranges directly to this interface.

use std::fmt::Debug;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::decode::VideoError;

/// Compressed container bytes, addressed by range.
///
/// Implementations are shared across a clip's decoders, so reads take `&self`
/// and must not disturb any position another reader depends on.
pub trait VideoSource: Send + Sync + Debug {
    /// Total size of the container in bytes.
    fn size(&self) -> u64;

    /// Fill `buf` from `offset`, returning how many bytes were read.
    ///
    /// A short read means the source ended, never that the caller should retry.
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, VideoError>;

    /// A filesystem path already holding these exact bytes, if there is one.
    ///
    /// Only for backends that cannot take a byte range -- the editor's FFmpeg
    /// decoder opens paths and nothing else. `None` means a caller that needs a
    /// path has to materialise one; it never means the source is unreadable.
    fn path(&self) -> Option<&Path> {
        None
    }
}

/// A container held in memory.
#[derive(Debug)]
pub struct MemorySource {
    bytes: Arc<[u8]>,
}

impl MemorySource {
    pub fn new(bytes: impl Into<Arc<[u8]>>) -> Arc<Self> {
        Arc::new(Self {
            bytes: bytes.into(),
        })
    }
}

impl VideoSource for MemorySource {
    fn size(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, VideoError> {
        let Ok(offset) = usize::try_from(offset) else {
            return Ok(0);
        };
        let Some(available) = self.bytes.get(offset..) else {
            return Ok(0);
        };
        let count = available.len().min(buf.len());
        buf[..count].copy_from_slice(&available[..count]);
        Ok(count)
    }
}

/// A container in an ordinary file.
#[derive(Debug)]
pub struct FileSource {
    file: File,
    path: PathBuf,
    size: u64,
}

impl FileSource {
    /// Open `path`, rejecting anything that is not a readable regular file.
    pub fn open(path: &Path) -> Result<Arc<Self>, VideoError> {
        // Windows cannot open a directory as an ordinary File. Check its type
        // first, then recheck the opened handle in case the path changed.
        if let Ok(metadata) = std::fs::metadata(path) {
            require_regular_file(&metadata)?;
        }
        let file = File::open(path)
            .map_err(|error| VideoError::Decode(format!("open video source: {error}")))?;
        let metadata = file
            .metadata()
            .map_err(|error| VideoError::Decode(format!("video source metadata: {error}")))?;
        require_regular_file(&metadata)?;
        if metadata.len() == 0 {
            return Err(VideoError::Empty);
        }
        Ok(Arc::new(Self {
            file,
            path: path.to_path_buf(),
            size: metadata.len(),
        }))
    }
}

fn require_regular_file(metadata: &std::fs::Metadata) -> Result<(), VideoError> {
    if metadata.is_file() {
        Ok(())
    } else {
        Err(VideoError::Unsupported(
            "video source is not a regular file".into(),
        ))
    }
}

impl VideoSource for FileSource {
    fn size(&self) -> u64 {
        self.size
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<usize, VideoError> {
        // Positioned reads rather than seek-then-read: the file is shared by
        // every decoder over this clip, and a shared cursor would make two of
        // them read each other's position.
        #[cfg(unix)]
        let result = std::os::unix::fs::FileExt::read_at(&self.file, buf, offset);
        #[cfg(windows)]
        let result = std::os::windows::fs::FileExt::seek_read(&self.file, buf, offset);
        result.map_err(|error| VideoError::Decode(format!("read video source: {error}")))
    }

    fn path(&self) -> Option<&Path> {
        Some(&self.path)
    }
}

#[cfg(test)]
#[path = "tests/source/mod.rs"]
mod tests;
