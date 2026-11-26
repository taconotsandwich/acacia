#[cfg(any(feature = "vorbis", feature = "opus"))]
use std::io::SeekFrom;
use std::io::{BufReader, Cursor, Read, Seek};
use std::path::Path;
use std::sync::Arc;

use acacia_audio_core::error::AudioError;

use super::decoder::storage::FILE_BUFFER_BYTES;
#[cfg(any(feature = "vorbis", feature = "opus"))]
use super::decoder::storage::OGG_TAIL_BYTES;
use super::io::MeasuredReader;

pub trait ReadSeek: Read + Seek + Send {}
impl<T: Read + Seek + Send> ReadSeek for T {}
pub type StreamReader = Box<dyn ReadSeek>;

#[derive(Clone, Debug)]
pub enum StreamSource {
    Bytes(Arc<[u8]>),
    Path(Arc<Path>),
}

mod limit;
use limit::LimitedReader;
pub use limit::ReadLimit;

impl StreamSource {
    pub fn open(&self) -> Result<StreamReader, AudioError> {
        self.reader(ReadLimit::default())
    }

    fn reader(&self, limit: ReadLimit) -> Result<StreamReader, AudioError> {
        match self {
            Self::Bytes(bytes) => Ok(Box::new(Cursor::new(Arc::clone(bytes)))),
            Self::Path(path) => Ok(Box::new(BufReader::with_capacity(
                FILE_BUFFER_BYTES,
                file(path, limit)?,
            ))),
        }
    }
}

fn file(
    path: &std::path::Path,
    limit: ReadLimit,
) -> Result<LimitedReader<MeasuredReader<std::fs::File>>, AudioError> {
    MeasuredReader::open(path)
        .map(|reader| LimitedReader { reader, limit })
        .map_err(|error| AudioError::Decode(format!("open audio stream: {error}")))
}

/// A decoder's readers share one live I/O policy, including readers recreated
/// for seeks. The raw asset source remains independent of playback policy.
#[derive(Clone, Debug)]
pub(crate) struct DecoderSource {
    #[cfg_attr(
        not(any(
            test,
            feature = "wav",
            feature = "vorbis",
            feature = "flac",
            feature = "mp3",
            feature = "opus",
            feature = "qoa"
        )),
        expect(dead_code, reason = "disabled decoders retain no reader")
    )]
    source: StreamSource,
    limit: ReadLimit,
    format: Option<(u32, u16)>,
}

impl DecoderSource {
    pub(crate) fn new(source: StreamSource, limit: ReadLimit) -> Self {
        Self {
            source,
            limit,
            format: None,
        }
    }

    pub(crate) fn with_format(mut self, sample_rate: u32, channels: u16) -> Self {
        self.format = Some((sample_rate, channels));
        self
    }

    pub(crate) fn read_limit(&self) -> ReadLimit {
        self.limit.clone()
    }

    #[cfg(any(
        feature = "wav",
        feature = "vorbis",
        feature = "flac",
        feature = "mp3",
        feature = "opus",
        feature = "qoa"
    ))]
    pub(crate) fn validate_format(
        &self,
        sample_rate: u32,
        channels: u16,
    ) -> Result<(), AudioError> {
        if self
            .format
            .is_some_and(|format| format != (sample_rate, channels))
        {
            return Err(AudioError::InvalidClipMetadata);
        }
        Ok(())
    }

    #[cfg(any(
        test,
        feature = "wav",
        feature = "vorbis",
        feature = "opus",
        feature = "qoa"
    ))]
    pub(crate) fn open(&self) -> Result<StreamReader, AudioError> {
        self.source.reader(self.limit.clone())
    }

    #[cfg(any(feature = "flac", feature = "mp3"))]
    pub(crate) fn media_source(
        &self,
    ) -> Result<Box<dyn symphonia::core::io::MediaSource>, AudioError> {
        match &self.source {
            StreamSource::Bytes(bytes) => Ok(Box::new(Cursor::new(Arc::clone(bytes)))),
            // Symphonia owns its parser buffer; cap reads beneath that buffer.
            StreamSource::Path(path) => Ok(Box::new(file(path, self.limit.clone())?)),
        }
    }

    #[cfg(any(feature = "vorbis", feature = "opus"))]
    pub(crate) fn ogg_end(&self, serial: u32) -> Option<u64> {
        let mut reader = self.open().ok()?;
        let length = reader.seek(SeekFrom::End(0)).ok()?;
        let start = length.saturating_sub(OGG_TAIL_BYTES as u64);
        reader.seek(SeekFrom::Start(start)).ok()?;
        let mut tail = vec![0; (length - start) as usize];
        reader.read_exact(&mut tail).ok()?;
        tail.windows(4)
            .enumerate()
            .rev()
            .find_map(|(offset, magic)| {
                (magic == b"OggS")
                    .then(|| crate::stream::probe::ogg_stream_end(&tail[offset..], serial))
                    .flatten()
            })
    }
}

#[cfg(test)]
#[path = "../tests/stream/source.rs"]
mod tests;

pub trait StreamSourceInternal: Sized {
    fn reader_storage_bytes(&self, buffered: bool) -> usize;
}

impl StreamSourceInternal for StreamSource {
    fn reader_storage_bytes(&self, buffered: bool) -> usize {
        match self {
            Self::Bytes(_) => size_of::<Cursor<Arc<[u8]>>>(),
            Self::Path(_) if buffered => {
                FILE_BUFFER_BYTES
                    + size_of::<BufReader<LimitedReader<MeasuredReader<std::fs::File>>>>()
            }
            Self::Path(_) => size_of::<LimitedReader<MeasuredReader<std::fs::File>>>(),
        }
    }
}
