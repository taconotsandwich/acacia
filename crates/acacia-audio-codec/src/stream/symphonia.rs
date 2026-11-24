//! Shared PCM buffering and accurate seeking for Symphonia audio codecs.

use std::sync::Arc;

use ::symphonia::core::codecs::audio::AudioDecoder as SymphoniaAudioDecoder;
use ::symphonia::core::formats::{FormatReader, SeekMode, SeekTo, TrackType};
use ::symphonia::core::io::MediaSource;
#[cfg(feature = "flac")]
use ::symphonia::core::io::MediaSourceStream;
use ::symphonia::core::units::Timestamp;
use ::symphonia::default::codecs;
#[cfg(feature = "flac")]
use ::symphonia::default::formats;
use acacia_loader::{AssetError, AssetLoader, LoadContext};

use crate::stream::decoder::AudioDecoder;
use crate::stream::load_clip;
use crate::stream::source::{DecoderSource, ReadLimit, StreamSource};
use acacia_audio_core::AudioCodec;
use acacia_audio_core::clip::AudioClip;
use acacia_audio_core::error::AudioError;
use acacia_audio_core::error::decode_error;

pub struct SymphoniaDecoder {
    reader: Box<dyn FormatReader + 'static>,
    decoder: Box<dyn SymphoniaAudioDecoder>,
    pcm: Vec<f32>,
    pcm_capacity: usize,
    pcm_start: usize,
    pcm_frames: usize,
    position: u64,
    sample_rate: u32,
    channels: u16,
    total_frames: Option<u64>,
    restart_timestamp: Option<i64>,
}

pub(super) fn control_storage_bytes(codec: AudioCodec) -> usize {
    match codec {
        #[cfg(feature = "flac")]
        AudioCodec::Flac => {
            size_of::<formats::FlacReader<'static>>() + size_of::<codecs::FlacDecoder>()
        }
        #[cfg(feature = "mp3")]
        AudioCodec::Mp3 => super::mp3::reader_storage_bytes() + size_of::<codecs::MpaDecoder>(),
        _ => unreachable!("enabled Symphonia streaming codec"),
    }
}

fn symphonia_error(error: impl std::fmt::Display) -> AudioError {
    AudioError::Decode(format!("Symphonia: {error}"))
}

impl SymphoniaDecoder {
    pub fn new(codec: AudioCodec, bytes: &[u8]) -> Result<Self, AudioError> {
        let metadata = if codec == AudioCodec::Mp3 {
            Some(super::mp3::probe_mp3(bytes)?)
        } else {
            None
        };
        let mut decoder = Self::from_source(codec, StreamSource::Bytes(Arc::from(bytes)))?;
        if let Some(metadata) = metadata {
            decoder.total_frames = metadata.total_frames;
        }
        Ok(decoder)
    }

    pub fn from_source(codec: AudioCodec, source: StreamSource) -> Result<Self, AudioError> {
        Self::from_configured_source(codec, DecoderSource::new(source, ReadLimit::default()))
    }

    pub(crate) fn from_configured_source(
        codec: AudioCodec,
        source: DecoderSource,
    ) -> Result<Self, AudioError> {
        // MediaSourceStream owns buffering, so file inputs need no second buffer.
        let media: Box<dyn MediaSource> = source.media_source()?;
        let reader: Box<dyn FormatReader> = match codec {
            #[cfg(feature = "flac")]
            AudioCodec::Flac => Box::new(
                formats::FlacReader::try_new(
                    MediaSourceStream::new(
                        media,
                        ::symphonia::core::io::MediaSourceStreamOptions {
                            buffer_len: super::decoder::storage::MEDIA_BUFFER_BYTES,
                        },
                    ),
                    Default::default(),
                )
                .map_err(symphonia_error)?,
            ),
            #[cfg(feature = "mp3")]
            AudioCodec::Mp3 => Box::new(super::mp3::open_reader(media)?),
            _ => {
                return Err(AudioError::UnsupportedFormat(format!(
                    "{codec:?} Symphonia decoder is disabled"
                )));
            }
        };
        let track = reader
            .default_track(TrackType::Audio)
            .ok_or_else(|| decode_error("Audio track is missing"))?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|params| params.audio())
            .ok_or_else(|| decode_error("Audio parameters are missing"))?;
        let channels = params
            .channels
            .as_ref()
            .map(|channels| channels.count())
            .filter(|count| (1..=8).contains(count))
            .ok_or_else(|| decode_error("Audio channel count is out of range"))?
            as u16;
        let sample_rate = params
            .sample_rate
            .filter(|rate| *rate > 0)
            .ok_or_else(|| decode_error("Audio sample rate is zero"))?;
        source.validate_format(sample_rate, channels)?;
        let total_frames = track.num_frames;
        let restart_timestamp =
            (codec == AudioCodec::Mp3).then_some(-i64::from(track.delay.unwrap_or(0)));
        let options =
            ::symphonia::core::codecs::audio::AudioDecoderOptions::default().gapless(true);
        let decoder: Box<dyn SymphoniaAudioDecoder> = match codec {
            #[cfg(feature = "flac")]
            AudioCodec::Flac => {
                Box::new(codecs::FlacDecoder::try_new(params, &options).map_err(symphonia_error)?)
            }
            #[cfg(feature = "mp3")]
            AudioCodec::Mp3 => {
                if params.codec != ::symphonia::core::codecs::audio::well_known::CODEC_ID_MP3 {
                    return Err(decode_error("MPEG audio payload is not MP3 (Layer III)"));
                }
                Box::new(codecs::MpaDecoder::try_new(params, &options).map_err(symphonia_error)?)
            }
            _ => {
                return Err(AudioError::UnsupportedFormat(format!(
                    "{codec:?} Symphonia decoder is disabled"
                )));
            }
        };
        Ok(Self {
            reader,
            decoder,
            pcm: Vec::new(),
            pcm_capacity: super::decoder::storage::pcm_block_frames(codec) * usize::from(channels),
            pcm_start: 0,
            pcm_frames: 0,
            position: 0,
            sample_rate,
            channels,
            total_frames,
            // MP3 reservoir recovery after an arbitrary packet seek does not
            // reproduce uninterrupted VBR PCM. Rebuild that state from the
            // stream start; FLAC retains its indexed packet seek.
            restart_timestamp,
        })
    }

    fn fill_block(&mut self) -> Result<bool, AudioError> {
        loop {
            let Some(packet) = self.reader.next_packet().map_err(symphonia_error)? else {
                if self
                    .total_frames
                    .is_some_and(|frames| self.position < frames)
                {
                    return Err(decode_error(
                        "Audio stream ended before its declared frame count",
                    ));
                }
                return Ok(false);
            };
            let buffer = self.decoder.decode(&packet).map_err(symphonia_error)?;
            if buffer.spec().rate() != self.sample_rate
                || buffer.spec().channels().count() != usize::from(self.channels)
            {
                return Err(decode_error(
                    "Audio block changes sample rate or channel count",
                ));
            }
            let frames = buffer.frames();
            if frames == 0 {
                continue;
            }
            let samples = buffer.samples_interleaved();
            if samples > self.pcm_capacity {
                return Err(decode_error("Audio block exceeds codec frame capacity"));
            }
            if samples > self.pcm.capacity() {
                self.pcm
                    .try_reserve_exact(samples - self.pcm.len())
                    .map_err(|_| decode_error("codec PCM allocation failed"))?;
            }
            self.pcm.resize(samples, 0.0);
            buffer.copy_to_slice_interleaved(&mut self.pcm);
            self.pcm_start = 0;
            self.pcm_frames = frames;
            return Ok(true);
        }
    }
}

impl AudioDecoder for SymphoniaDecoder {
    fn decode(&mut self, output: &mut [f32], max_frames: usize) -> Result<usize, AudioError> {
        let channels = usize::from(self.channels);
        let wanted = max_frames.min(output.len() / channels);
        let mut written = 0;
        while written < wanted {
            if self.pcm_start == self.pcm_frames && !self.fill_block()? {
                break;
            }
            let frames = (self.pcm_frames - self.pcm_start).min(wanted - written);
            let src = self.pcm_start * channels;
            let dst = written * channels;
            let len = frames * channels;
            output[dst..dst + len].copy_from_slice(&self.pcm[src..src + len]);
            self.pcm_start += frames;
            self.position += frames as u64;
            written += frames;
        }
        Ok(written)
    }

    fn seek(&mut self, sample_position: u64) -> Result<u64, AudioError> {
        let target = self
            .total_frames
            .map_or(sample_position, |total| sample_position.min(total));
        if target >= self.position
            && target - self.position <= (self.pcm_frames - self.pcm_start) as u64
        {
            self.pcm_start += (target - self.position) as usize;
            self.position = target;
            return Ok(target);
        }
        // Seeking to EOF means finding the last packet and consuming its tail;
        // the format reader seeks to packets containing samples, not past them.
        let seek_sample = self
            .total_frames
            .map_or(target, |total| target.min(total.saturating_sub(1)));
        let timestamp = match self.restart_timestamp {
            Some(timestamp) => timestamp,
            None => i64::try_from(seek_sample)
                .map_err(|_| decode_error("Audio seek position is out of range"))?,
        };
        let seeked = self
            .reader
            .seek(
                SeekMode::Accurate,
                SeekTo::Timestamp {
                    ts: Timestamp::new(timestamp),
                    track_id: 0,
                },
            )
            .map_err(symphonia_error)?;
        let actual = u64::try_from(seeked.actual_ts.get().max(0))
            .ok()
            .filter(|actual| *actual <= target)
            .ok_or_else(|| decode_error("Audio seek skipped the requested sample"))?;
        self.decoder.reset();
        self.pcm_start = 0;
        self.pcm_frames = 0;
        self.position = actual;
        while self.position < target {
            if self.pcm_start == self.pcm_frames && !self.fill_block()? {
                break;
            }
            let remaining = usize::try_from(target - self.position).unwrap_or(usize::MAX);
            let frames = (self.pcm_frames - self.pcm_start).min(remaining);
            self.pcm_start += frames;
            self.position += frames as u64;
        }
        Ok(self.position)
    }

    fn total_frames(&self) -> Option<u64> {
        self.total_frames
    }
    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }
    fn channels(&self) -> u16 {
        self.channels
    }
}

pub struct SymphoniaLoader {
    codec: AudioCodec,
}

impl SymphoniaLoader {
    pub fn new(codec: AudioCodec) -> Self {
        Self { codec }
    }
}

impl AssetLoader for SymphoniaLoader {
    type Asset = AudioClip;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<AudioClip, AssetError> {
        let (name, extension) = match self.codec {
            AudioCodec::Flac => ("FLAC", "flac"),
            AudioCodec::Mp3 => ("MP3", "mp3"),
            _ => {
                return Err(AssetError::Deserialize(
                    "unsupported Symphonia audio codec".into(),
                ));
            }
        };
        load_clip(bytes, ctx, self.codec, name, extension, |bytes| {
            SymphoniaDecoder::new(self.codec, bytes)
        })
    }

    fn extensions(&self) -> &[&str] {
        match self.codec {
            AudioCodec::Flac => &["flac"],
            AudioCodec::Mp3 => &["mp3"],
            _ => &[],
        }
    }
}

#[cfg(all(test, feature = "flac"))]
#[path = "../tests/stream/flac/mod.rs"]
mod flac_tests;

#[cfg(all(test, feature = "mp3"))]
#[path = "../tests/stream/mp3/mod.rs"]
mod mp3_tests;
