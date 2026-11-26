use std::sync::Arc;

use super::source::{DecoderSource, ReadLimit, StreamSource};
use acacia_audio_core::AudioCodec;
use acacia_audio_core::error::AudioError;

pub mod storage;

pub fn codec_enabled(codec: AudioCodec) -> bool {
    match codec {
        AudioCodec::Wav => cfg!(feature = "wav"),
        AudioCodec::Vorbis => cfg!(feature = "vorbis"),
        AudioCodec::Flac => cfg!(feature = "flac"),
        AudioCodec::Mp3 => cfg!(feature = "mp3"),
        AudioCodec::Opus => cfg!(feature = "opus"),
        AudioCodec::Qoa => cfg!(feature = "qoa"),
    }
}

fn open_configured(
    codec: AudioCodec,
    source: DecoderSource,
) -> Result<Box<dyn AudioDecoder>, AudioError> {
    match codec {
        #[cfg(feature = "wav")]
        AudioCodec::Wav => Ok(Box::new(super::wav::WavDecoder::from_configured_source(
            source,
        )?)),
        #[cfg(feature = "vorbis")]
        AudioCodec::Vorbis => Ok(Box::new(
            super::vorbis::VorbisDecoder::from_configured_source(source)?,
        )),
        #[cfg(feature = "flac")]
        AudioCodec::Flac => Ok(Box::new(
            super::symphonia::SymphoniaDecoder::from_configured_source(codec, source)?,
        )),
        #[cfg(feature = "mp3")]
        AudioCodec::Mp3 => Ok(Box::new(
            super::symphonia::SymphoniaDecoder::from_configured_source(codec, source)?,
        )),
        #[cfg(feature = "opus")]
        AudioCodec::Opus => Ok(Box::new(super::opus::OpusDecoder::from_configured_source(
            source,
        )?)),
        #[cfg(feature = "qoa")]
        AudioCodec::Qoa => Ok(Box::new(super::qoa::QoaDecoder::from_configured_source(
            source,
        )?)),
        #[allow(unreachable_patterns)]
        _ => {
            let _ = source;
            Err(AudioError::UnsupportedFormat(format!(
                "{codec:?} decoder is disabled"
            )))
        }
    }
}

/// A decoder for a whole encoded file in memory, chosen by its codec. A codec
/// whose feature is off is an `UnsupportedFormat` error.
pub fn open_bytes(codec: AudioCodec, bytes: &[u8]) -> Result<Box<dyn AudioDecoder>, AudioError> {
    open_configured(
        codec,
        DecoderSource::new(StreamSource::Bytes(Arc::from(bytes)), ReadLimit::default()),
    )
}

pub trait AudioDecoder: Send + 'static {
    /// Decode the next chunk of audio into the output buffer.
    /// Returns the number of frames decoded, or 0 at end-of-stream.
    fn decode(&mut self, output: &mut [f32], max_frames: usize) -> Result<usize, AudioError>;

    /// Seek to a sample position.
    fn seek(&mut self, sample_position: u64) -> Result<u64, AudioError>;

    /// Total number of frames in the stream, if known.
    fn total_frames(&self) -> Option<u64>;

    /// Sample rate of the decoded audio.
    fn sample_rate(&self) -> u32;

    /// Number of channels.
    fn channels(&self) -> u16;
}
