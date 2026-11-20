use super::AudioDecoder;
use crate::stream::source::StreamSourceInternal;
use crate::stream::source::{DecoderSource, ReadLimit, StreamSource};
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioCodec, AudioError, AudioMemory, AudioMemoryCategory};

pub(crate) const FILE_BUFFER_BYTES: usize = 8 * 1024;
pub(crate) const MEDIA_BUFFER_BYTES: usize = 64 * 1024;
pub(crate) const OGG_TAIL_BYTES: usize = 128 * 1024;
// Vorbis I permits blocks of up to 8192 samples per channel.
pub(crate) const VORBIS_BLOCK_FRAMES: usize = 8192;

#[cfg(any(feature = "flac", feature = "mp3"))]
pub(crate) fn pcm_block_frames(codec: AudioCodec) -> usize {
    match codec {
        // RFC 9639 section 4.1: the maximum FLAC block is 65535 samples.
        AudioCodec::Flac => 65_535,
        // Symphonia's MPEG audio output buffer holds at most 1152 frames.
        AudioCodec::Mp3 => 1152,
        _ => unreachable!("Symphonia streaming codec"),
    }
}

/// Reserve engine-owned decoder objects and buffers before entering the worker queue.
/// The capacity includes replacement overlap during block growth and seeks;
/// opaque codec-library tables and packet parsing allocations are separate.
pub struct PreparedDecoder {
    codec: AudioCodec,
    source: DecoderSource,
    reservation: Option<MemoryReservation>,
}

impl PreparedDecoder {
    pub fn new(
        codec: AudioCodec,
        source: StreamSource,
        format: Option<(u32, u16)>,
        memory: Option<&AudioMemory>,
    ) -> Result<Self, AudioError> {
        if !super::codec_enabled(codec) {
            return Err(AudioError::UnsupportedFormat(format!(
                "{codec:?} decoder is disabled"
            )));
        }
        if let Some((sample_rate, channels)) = format
            && (sample_rate == 0
                || channels == 0
                || usize::from(channels) > acacia_audio_core::MAX_AUDIO_CHANNELS)
        {
            return Err(AudioError::InvalidClipMetadata);
        }
        // Synchronous bank imports do not know their format yet. Reserve the
        // supported codec width before opening; queued playback supplies its
        // known format and pays only for that channel count.
        let channels = format.map_or_else(
            || match codec {
                AudioCodec::Wav => acacia_audio_core::MAX_AUDIO_CHANNELS,
                AudioCodec::Opus | AudioCodec::Mp3 => 2,
                _ => 8,
            },
            |(_, channels)| usize::from(channels),
        );
        let bytes = working_bytes(codec, &source, channels);
        let path = match (memory, &source) {
            (Some(memory), StreamSource::Path(path)) => memory.prepare_path(path)?,
            _ => None,
        };
        let reservation = memory
            .map(|memory| memory.reserve(AudioMemoryCategory::Streams, bytes as u64))
            .transpose()?;
        let limit = ReadLimit::new(super::super::buffers::default_read_chunk_bytes(), memory)?;
        if let Some(path) = path {
            memory
                .expect("path admission has a memory owner")
                .finish_path(path);
        }
        let mut source = DecoderSource::new(source, limit);
        if let Some((sample_rate, channels)) = format {
            source = source.with_format(sample_rate, channels);
        }
        Ok(Self {
            codec,
            source,
            reservation,
        })
    }

    pub fn read_limit(&self) -> ReadLimit {
        self.source.read_limit()
    }

    pub fn open(self, read_chunk_bytes: u32) -> Result<Box<dyn AudioDecoder>, AudioError> {
        self.source.read_limit().set(read_chunk_bytes);
        let decoder = super::open_configured(self.codec, self.source)?;
        Ok(Box::new(ReservedDecoder {
            decoder,
            _reservation: self.reservation,
        }))
    }
}

fn working_bytes(codec: AudioCodec, source: &StreamSource, channels: usize) -> usize {
    let reader = source.reader_storage_bytes(true);
    let payload = match codec {
        AudioCodec::Wav => reader,
        // A seek or the end-granule scan can open a second file reader.
        AudioCodec::Vorbis => {
            2 * reader + OGG_TAIL_BYTES + 2 * VORBIS_BLOCK_FRAMES * channels * size_of::<i16>()
        }
        #[cfg(feature = "opus")]
        AudioCodec::Opus => {
            2 * reader
                + OGG_TAIL_BYTES
                + super::super::opus::MAX_FRAME_SAMPLES * channels * size_of::<f32>()
        }
        #[cfg(feature = "qoa")]
        AudioCodec::Qoa => {
            use super::super::qoa::{FRAME_LEN, Lms, frame_size};
            reader
                + frame_size(channels, FRAME_LEN)
                + channels * size_of::<Lms>()
                + FRAME_LEN * channels * size_of::<f32>()
        }
        #[cfg(any(feature = "flac", feature = "mp3"))]
        AudioCodec::Flac | AudioCodec::Mp3 => {
            source.reader_storage_bytes(false)
                + MEDIA_BUFFER_BYTES
                + 2 * pcm_block_frames(codec) * channels * size_of::<f32>()
        }
        #[allow(unreachable_patterns)]
        _ => unreachable!("enabled streaming codec"),
    };
    payload + decoder_storage_bytes(codec) + size_of::<ReservedDecoder>()
}

fn decoder_storage_bytes(codec: AudioCodec) -> usize {
    match codec {
        #[cfg(feature = "wav")]
        AudioCodec::Wav => size_of::<super::super::wav::WavDecoder>(),
        #[cfg(feature = "vorbis")]
        AudioCodec::Vorbis => size_of::<super::super::vorbis::VorbisDecoder>(),
        #[cfg(feature = "opus")]
        AudioCodec::Opus => size_of::<super::super::opus::OpusDecoder>(),
        #[cfg(feature = "qoa")]
        AudioCodec::Qoa => size_of::<super::super::qoa::QoaDecoder>(),
        #[cfg(any(feature = "flac", feature = "mp3"))]
        AudioCodec::Flac | AudioCodec::Mp3 => {
            size_of::<super::super::symphonia::SymphoniaDecoder>()
                + super::super::symphonia::control_storage_bytes(codec)
        }
        #[allow(unreachable_patterns)]
        _ => unreachable!("enabled streaming codec"),
    }
}

struct ReservedDecoder {
    decoder: Box<dyn AudioDecoder>,
    // Fields drop in order: release the reservation after all codec buffers.
    _reservation: Option<MemoryReservation>,
}

impl AudioDecoder for ReservedDecoder {
    fn decode(&mut self, output: &mut [f32], max_frames: usize) -> Result<usize, AudioError> {
        self.decoder.decode(output, max_frames)
    }

    fn seek(&mut self, sample_position: u64) -> Result<u64, AudioError> {
        self.decoder.seek(sample_position)
    }

    fn total_frames(&self) -> Option<u64> {
        self.decoder.total_frames()
    }

    fn sample_rate(&self) -> u32 {
        self.decoder.sample_rate()
    }

    fn channels(&self) -> u16 {
        self.decoder.channels()
    }
}

#[cfg(all(test, feature = "wav"))]
#[path = "../../tests/stream/decoder_memory.rs"]
mod tests;
