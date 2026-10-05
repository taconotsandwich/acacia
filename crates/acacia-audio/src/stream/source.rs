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

impl StreamSource {
    pub fn open(&self) -> Result<StreamReader, AudioError> {
        match self {
            Self::Bytes(bytes) => Ok(Box::new(Cursor::new(Arc::clone(bytes)))),
            Self::Path(path) => MeasuredReader::open(path)
                .map(|file| Box::new(BufReader::new(file)) as StreamReader)
                .map_err(|error| AudioError::Decode(format!("open audio stream: {error}"))),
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
