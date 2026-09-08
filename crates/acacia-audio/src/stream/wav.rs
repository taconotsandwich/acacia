use super::decoder::AudioDecoder;
use super::source::{StreamReader, StreamSource};
use super::{decode_error, load_clip};
use crate::error::AudioError;
use crate::{AudioClip, AudioCodec};
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use std::sync::Arc;

pub struct WavDecoder {
    reader: hound::WavReader<StreamReader>,
    total_frames: u64,
}
impl WavDecoder {
    pub fn new(bytes: &[u8]) -> Result<Self, AudioError> {
        Self::from_source(StreamSource::Bytes(Arc::from(bytes)))
    }
    pub fn from_source(source: StreamSource) -> Result<Self, AudioError> {
        let reader = hound::WavReader::new(source.open()?)
            .map_err(|error| AudioError::Decode(error.to_string()))?;
        let spec = reader.spec();
        if spec.channels == 0 || spec.channels > 8 || spec.sample_rate == 0 {
            return Err(decode_error(
                "WAV channel count or sample rate is out of range",
            ));
        }
        if !(1..=32).contains(&spec.bits_per_sample) {
            return Err(decode_error("WAV bit depth is out of range"));
        }
        let total_frames = u64::from(reader.duration());
        Ok(Self {
            reader,
            total_frames,
        })
    }
}
impl AudioDecoder for WavDecoder {
    fn decode(&mut self, output: &mut [f32], max_frames: usize) -> Result<usize, AudioError> {
        let spec = self.reader.spec();
        let channels = usize::from(spec.channels);
        let samples = max_frames.min(output.len() / channels) * channels;
        let mut written = 0;
        match spec.sample_format {
            hound::SampleFormat::Float => {
                for (target, sample) in output[..samples]
                    .iter_mut()
                    .zip(self.reader.samples::<f32>())
                {
                    let sample = sample.map_err(|error| AudioError::Decode(error.to_string()))?;
                    *target = if sample.is_finite() { sample } else { 0.0 };
                    written += 1;
                }
            }
            hound::SampleFormat::Int => {
                let scale = (1u64 << (spec.bits_per_sample - 1)) as f32;
                for (target, sample) in output[..samples]
                    .iter_mut()
                    .zip(self.reader.samples::<i32>())
                {
                    let sample = sample.map_err(|error| AudioError::Decode(error.to_string()))?;
                    *target = sample as f32 / scale;
                    written += 1;
                }
            }
        }
        Ok(written / channels)
    }
    fn seek(&mut self, sample_position: u64) -> Result<u64, AudioError> {
        let position = sample_position.min(self.total_frames);
        self.reader
            .seek(position as u32)
            .map_err(|error| AudioError::Decode(error.to_string()))?;
        Ok(position)
    }
    fn total_frames(&self) -> Option<u64> {
        Some(self.total_frames)
    }
    fn sample_rate(&self) -> u32 {
        self.reader.spec().sample_rate
    }
    fn channels(&self) -> u16 {
        self.reader.spec().channels
    }
}

pub struct WavLoader;
impl AssetLoader for WavLoader {
    type Asset = AudioClip;
    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<AudioClip, AssetError> {
        load_clip(bytes, ctx, AudioCodec::Wav, "Wav", "wav", WavDecoder::new)
    }
    fn extensions(&self) -> &[&str] {
        &["wav"]
    }
}
#[cfg(test)]
#[path = "../tests/stream/wav/mod.rs"]
mod tests;
