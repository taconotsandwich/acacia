#[cfg(any(feature = "vorbis", feature = "opus"))]
use std::io::SeekFrom;
use std::io::{BufReader, Cursor, Read, Seek};
use std::path::PathBuf;
use std::sync::Arc;

use crate::error::AudioError;

use super::io::MeasuredReader;

pub trait ReadSeek: Read + Seek + Send {}
impl<T: Read + Seek + Send> ReadSeek for T {}
pub type StreamReader = Box<dyn ReadSeek>;

#[derive(Clone, Debug)]
pub enum StreamSource {
    Bytes(Arc<[u8]>),
    Path(PathBuf),
}

mod limit;
use limit::LimitedReader;
pub(crate) use limit::ReadLimit;

impl StreamSource {
    pub fn open(&self) -> Result<StreamReader, AudioError> {
        DecoderSource::new(self.clone(), ReadLimit::default()).open()
    }
}

/// A decoder's readers share one live I/O policy, including readers recreated
/// for seeks. The raw asset source remains independent of playback policy.
#[derive(Clone, Debug)]
pub(crate) struct DecoderSource {
    source: StreamSource,
    limit: ReadLimit,
}

impl DecoderSource {
    pub(crate) fn new(source: StreamSource, limit: ReadLimit) -> Self {
        Self { source, limit }
    }

    fn file(
        &self,
        path: &std::path::Path,
    ) -> Result<LimitedReader<MeasuredReader<std::fs::File>>, AudioError> {
        MeasuredReader::open(path)
            .map(|reader| LimitedReader {
                reader,
                limit: self.limit.clone(),
            })
            .map_err(|error| AudioError::Decode(format!("open audio stream: {error}")))
    }

    pub(crate) fn open(&self) -> Result<StreamReader, AudioError> {
        match &self.source {
            StreamSource::Bytes(bytes) => Ok(Box::new(Cursor::new(Arc::clone(bytes)))),
            StreamSource::Path(path) => Ok(Box::new(BufReader::new(self.file(path)?))),
        }
    }

    #[cfg(any(feature = "flac", feature = "mp3"))]
    pub(crate) fn media_source(
        &self,
    ) -> Result<Box<dyn symphonia::core::io::MediaSource>, AudioError> {
        match &self.source {
            StreamSource::Bytes(bytes) => Ok(Box::new(Cursor::new(Arc::clone(bytes)))),
            // Symphonia owns its parser buffer; cap reads beneath that buffer.
            StreamSource::Path(path) => Ok(Box::new(self.file(path)?)),
        }
    }

    #[cfg(any(feature = "vorbis", feature = "opus"))]
    pub(crate) fn ogg_end(&self, serial: u32) -> Option<u64> {
        let mut reader = self.open().ok()?;
        let length = reader.seek(SeekFrom::End(0)).ok()?;
        let start = length.saturating_sub(131_072);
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
