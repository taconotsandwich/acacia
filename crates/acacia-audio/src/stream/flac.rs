//! FLAC decoding through claxon, one block per read.

use std::sync::Arc;

use acacia_loader::{AssetError, AssetLoader, LoadContext};

use crate::clip::AudioClip;
use crate::error::AudioError;
use crate::stream::decoder::AudioDecoder;
use crate::stream::source::{StreamReader, StreamSource};
use crate::stream::{decode_error, load_clip};
use crate::AudioCodec;

type Reader = claxon::FlacReader<StreamReader>;

pub struct FlacDecoder {
    source: StreamSource,
    reader: Reader,
    block: Vec<i32>,
    pcm: Vec<f32>,
    pcm_start: usize,
    pcm_frames: usize,
    position: u64,
    sample_rate: u32,
    channels: u16,
    scale: f32,
    total_frames: Option<u64>,
}

fn open(source: &StreamSource) -> Result<Reader, AudioError> {
    claxon::FlacReader::new(source.open()?).map_err(|e| AudioError::Decode(format!("FLAC: {e}")))
}

impl FlacDecoder {
    pub fn new(bytes: &[u8]) -> Result<Self, AudioError> {
        Self::from_source(StreamSource::Bytes(Arc::from(bytes)))
    }

    pub fn from_source(source: StreamSource) -> Result<Self, AudioError> {
        let reader = open(&source)?;
        let info = reader.streaminfo();
        let channels = u16::try_from(info.channels)
            .ok()
            .filter(|channels| (1..=8).contains(channels))
            .ok_or_else(|| decode_error("FLAC channel count is out of range"))?;
        if info.sample_rate == 0 {
            return Err(decode_error("FLAC sample rate is zero"));
        }
        if !(4..=32).contains(&info.bits_per_sample) {
            return Err(decode_error("FLAC bit depth is out of range"));
        }
        let scale = 1.0 / (1u64 << (info.bits_per_sample - 1)) as f32;
        Ok(Self {
            source,
            reader,
            block: Vec::new(),
            pcm: Vec::new(),
            pcm_start: 0,
            pcm_frames: 0,
            position: 0,
            sample_rate: info.sample_rate,
            channels,
            scale,
            total_frames: info.samples,
        })
    }

    /// Decode the next block into `pcm`; false at end of stream.
    fn fill_block(&mut self) -> Result<bool, AudioError> {
        let buffer = std::mem::take(&mut self.block);
        let block = match self.reader.blocks().read_next_or_eof(buffer) {
            Ok(Some(block)) => block,
            Ok(None) => return Ok(false),
            Err(error) => return Err(AudioError::Decode(error.to_string())),
        };
        let channels = usize::from(self.channels);
        if block.channels() as usize != channels {
            return Err(decode_error("FLAC block changes channel count"));
        }
        let frames = block.duration() as usize;
        self.pcm.resize(frames * channels, 0.0);
        for channel in 0..channels {
            let samples = block.channel(channel as u32);
            for (frame, sample) in samples.iter().enumerate() {
                self.pcm[frame * channels + channel] = *sample as f32 * self.scale;
            }
        }
        self.block = block.into_buffer();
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

    /// claxon exposes no seek: a backward seek reopens the stream at its first
    /// frame and every seek then decodes forward to the target. The streaming
    /// worker seeks on loop restarts and explicit repositioning only, so one
    /// linear decode there costs less than maintaining a frame index over the
    /// FLAC sync codes would.
    fn seek(&mut self, sample_position: u64) -> Result<u64, AudioError> {
        let target = match self.total_frames {
            Some(total) => sample_position.min(total),
            None => sample_position,
        };
        if target < self.position {
            self.reader = open(&self.source)?;
            self.block.clear();
            self.pcm_start = 0;
            self.pcm_frames = 0;
            self.position = 0;
        }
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
