//! FLAC decoding with indexed or binary-search seeking through Symphonia.

use std::fs::File;
use std::io::Cursor;
use std::sync::Arc;

use acacia_loader::{AssetError, AssetLoader, LoadContext};
use symphonia::core::codecs::audio::AudioDecoder as SymphoniaAudioDecoder;
use symphonia::core::formats::{FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::units::Timestamp;
use symphonia::default::{codecs, formats};

use crate::clip::AudioClip;
use crate::error::AudioError;
use crate::stream::decoder::AudioDecoder;
use crate::stream::source::StreamSource;
use crate::stream::{decode_error, load_clip};
use crate::AudioCodec;

pub struct FlacDecoder {
    reader: formats::FlacReader<'static>,
    decoder: codecs::FlacDecoder,
    pcm: Vec<f32>,
    pcm_start: usize,
    pcm_frames: usize,
    position: u64,
    sample_rate: u32,
    channels: u16,
    total_frames: Option<u64>,
}

fn flac_error(error: impl std::fmt::Display) -> AudioError {
    AudioError::Decode(format!("FLAC: {error}"))
}

impl FlacDecoder {
    pub fn new(bytes: &[u8]) -> Result<Self, AudioError> {
        Self::from_source(StreamSource::Bytes(Arc::from(bytes)))
    }

    pub fn from_source(source: StreamSource) -> Result<Self, AudioError> {
        // MediaSourceStream owns buffering, so file inputs need no second buffer.
        let source: Box<dyn MediaSource> = match source {
            StreamSource::Bytes(bytes) => Box::new(Cursor::new(bytes)),
            StreamSource::Path(path) => Box::new(File::open(path).map_err(flac_error)?),
        };
        let reader = formats::FlacReader::try_new(
            MediaSourceStream::new(source, Default::default()),
            Default::default(),
        )
        .map_err(flac_error)?;
        let track = reader
            .default_track(TrackType::Audio)
            .ok_or_else(|| decode_error("FLAC audio track is missing"))?;
        let params = track
            .codec_params
            .as_ref()
            .and_then(|params| params.audio())
            .ok_or_else(|| decode_error("FLAC audio parameters are missing"))?;
        let channels = params
            .channels
            .as_ref()
            .map(|channels| channels.count())
            .filter(|count| (1..=8).contains(count))
            .ok_or_else(|| decode_error("FLAC channel count is out of range"))?
            as u16;
        let sample_rate = params
            .sample_rate
            .filter(|rate| *rate > 0)
            .ok_or_else(|| decode_error("FLAC sample rate is zero"))?;
        let total_frames = track.num_frames;
        let decoder =
            codecs::FlacDecoder::try_new(params, &Default::default()).map_err(flac_error)?;
        Ok(Self {
            reader,
            decoder,
            pcm: Vec::new(),
            pcm_start: 0,
            pcm_frames: 0,
            position: 0,
            sample_rate,
            channels,
            total_frames,
        })
    }

    fn fill_block(&mut self) -> Result<bool, AudioError> {
        let Some(packet) = self.reader.next_packet().map_err(flac_error)? else {
            return Ok(false);
        };
        let buffer = self.decoder.decode(&packet).map_err(flac_error)?;
        if buffer.spec().rate() != self.sample_rate
            || buffer.spec().channels().count() != usize::from(self.channels)
        {
            return Err(decode_error(
                "FLAC block changes sample rate or channel count",
            ));
        }
        let frames = buffer.frames();
        if frames == 0 {
            return Err(decode_error("FLAC block has no audio frames"));
        }
        self.pcm.resize(buffer.samples_interleaved(), 0.0);
        buffer.copy_to_slice_interleaved(&mut self.pcm);
        self.pcm_start = 0;
        self.pcm_frames = frames;
        Ok(true)
    }
}

impl AudioDecoder for FlacDecoder {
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
        let timestamp = i64::try_from(seek_sample)
            .map_err(|_| decode_error("FLAC seek position is out of range"))?;
        let seeked = self
            .reader
            .seek(
                SeekMode::Accurate,
                SeekTo::Timestamp {
                    ts: Timestamp::new(timestamp),
                    track_id: 0,
                },
            )
            .map_err(flac_error)?;
        let actual = u64::try_from(seeked.actual_ts.get())
            .ok()
            .filter(|actual| *actual <= target)
            .ok_or_else(|| decode_error("FLAC seek skipped the requested sample"))?;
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

pub struct FlacLoader;

impl AssetLoader for FlacLoader {
    type Asset = AudioClip;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<AudioClip, AssetError> {
        load_clip(
            bytes,
            ctx,
            AudioCodec::Flac,
            "FLAC",
            "flac",
            FlacDecoder::new,
        )
    }

    fn extensions(&self) -> &[&str] {
        &["flac"]
    }
}

#[cfg(test)]
#[path = "../tests/stream/flac/mod.rs"]
mod tests;
