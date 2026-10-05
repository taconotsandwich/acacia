use std::io::{self, Read, Seek, SeekFrom};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Clone, Debug)]
pub(crate) struct ReadLimit(Arc<AtomicU32>);

impl Default for ReadLimit {
    fn default() -> Self {
        Self::new(super::super::buffers::default_read_chunk_bytes())
    }
}

impl ReadLimit {
    pub(crate) fn new(bytes: u32) -> Self {
        debug_assert!(bytes > 0);
        Self(Arc::new(AtomicU32::new(bytes)))
    }

    pub(crate) fn set(&self, bytes: u32) {
        debug_assert!(bytes > 0);
        self.0.store(bytes, Ordering::Relaxed);
    }

    fn bytes(&self) -> usize {
        self.0.load(Ordering::Relaxed) as usize
    }
}

pub(super) struct LimitedReader<T> {
    pub(super) reader: T,
    pub(super) limit: ReadLimit,
}

impl<T: Read> Read for LimitedReader<T> {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        let count = output.len().min(self.limit.bytes());
        self.reader.read(&mut output[..count])
    }
}

impl<T: Seek> Seek for LimitedReader<T> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.reader.seek(position)
    }
}

#[cfg(any(feature = "flac", feature = "mp3"))]
impl<T: symphonia::core::io::MediaSource> symphonia::core::io::MediaSource for LimitedReader<T> {
    fn is_seekable(&self) -> bool {
        self.reader.is_seekable()
    }
    fn byte_len(&self) -> Option<u64> {
        self.reader.byte_len()
    }
}
