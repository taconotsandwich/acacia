use std::io::{self, Read, Seek, SeekFrom};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

#[derive(Clone, Debug)]
pub(crate) struct ReadLimit(Arc<ReadLimitState>);

#[derive(Debug)]
struct ReadLimitState {
    bytes: AtomicU32,
    _storage: Option<crate::memory::MemoryReservation>,
}

impl Default for ReadLimit {
    fn default() -> Self {
        Self::new(super::super::buffers::default_read_chunk_bytes(), None)
            .expect("standalone read limit has no memory quota")
    }
}

impl ReadLimit {
    pub(crate) fn storage_bytes() -> usize {
        crate::memory::arc_storage_bytes::<ReadLimitState>()
    }

    pub(crate) fn new(
        bytes: u32,
        memory: Option<&crate::AudioMemory>,
    ) -> Result<Self, crate::AudioError> {
        debug_assert!(bytes > 0);
        let storage = memory
            .map(|memory| {
                memory.reserve(
                    crate::AudioMemoryCategory::Streams,
                    Self::storage_bytes() as u64,
                )
            })
            .transpose()?;
        Ok(Self(Arc::new(ReadLimitState {
            bytes: AtomicU32::new(bytes),
            _storage: storage,
        })))
    }

    pub(crate) fn set(&self, bytes: u32) {
        debug_assert!(bytes > 0);
        self.0.bytes.store(bytes, Ordering::Relaxed);
    }

    fn bytes(&self) -> usize {
        self.0.bytes.load(Ordering::Relaxed) as usize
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
