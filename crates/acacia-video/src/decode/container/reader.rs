use std::io::{Read, Seek, SeekFrom};
use std::sync::Arc;

use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader};
use symphonia::core::io::{MediaSource, MediaSourceStream, MediaSourceStreamOptions};
use symphonia::core::meta::MetadataOptions;

use crate::decode::{InterruptFlag, VideoError};
use crate::source::VideoSource;

/// A [`VideoSource`] presented as the `Read + Seek` stream Symphonia wants.
///
/// The cursor lives here rather than in the source: sources are shared between
/// a clip's decoders and read positionally for that reason, so each demuxer
/// needs its own position.
struct SourceReader {
    source: Arc<dyn VideoSource>,
    position: u64,
    size: u64,
    interrupt: Arc<InterruptFlag>,
}

impl SourceReader {
    fn new(source: Arc<dyn VideoSource>, interrupt: Arc<InterruptFlag>) -> Self {
        let size = source.size();
        Self {
            source,
            position: 0,
            size,
            interrupt,
        }
    }
}

impl Read for SourceReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        // The one place a decoder can wait for something outside itself.
        // `VideoSource` is a public trait, so a caller's own reader may block
        // for as long as it likes, and refusing here is what bounds every loop
        // Symphonia runs -- probe, seek, and packet read alike -- without
        // threading a check through each of them.
        //
        // Deliberately not `ErrorKind::Interrupted`: that kind means *retry*
        // by long convention, which is the opposite of what this says.
        if self.interrupt.is_set() {
            return Err(std::io::Error::other("video decode was interrupted"));
        }
        let read = self
            .source
            .read_at(self.position, buf)
            .map_err(std::io::Error::other)?;
        self.position += read as u64;
        Ok(read)
    }
}

impl Seek for SourceReader {
    fn seek(&mut self, from: SeekFrom) -> std::io::Result<u64> {
        // Seeking past the end is legal and reads nothing, which is how
        // `File` behaves; seeking before the start is an error, which is also
        // how `File` behaves.
        let target = match from {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::End(delta) => self.size.checked_add_signed(delta),
            SeekFrom::Current(delta) => self.position.checked_add_signed(delta),
        };
        let Some(target) = target else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "seek before the start of the video source",
            ));
        };
        self.position = target;
        Ok(target)
    }
}

impl MediaSource for SourceReader {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.size)
    }
}

/// Build a Symphonia reader over `source` from its first byte.
///
/// The filename extension is a hint only. A source read out of a packed
/// archive has no name, so format detection has to work from the bytes, and
/// passing a hint just saves Symphonia trying the other readers first.
pub(super) fn probe(
    source: Arc<dyn VideoSource>,
    extension: Option<&str>,
    interrupt: Arc<InterruptFlag>,
) -> Result<Box<dyn FormatReader>, VideoError> {
    let mut hint = Hint::new();
    if let Some(extension) = extension {
        hint.with_extension(extension);
    }
    let stream = MediaSourceStream::new(
        Box::new(SourceReader::new(source, interrupt)),
        MediaSourceStreamOptions::default(),
    );
    symphonia::default::get_probe()
        .probe(
            &hint,
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|error| VideoError::Unsupported(format!("open container: {error}")))
}
