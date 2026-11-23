use super::decoder::AudioDecoder;
use super::load_clip;
use super::source::{DecoderSource, ReadLimit, StreamReader, StreamSource};
use acacia_audio_core::error::AudioError;
use acacia_audio_core::{AudioClip, AudioCodec};
use acacia_audio_core::{wav_format::WavFormat, wav_format::io_error};
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use std::io::{Read, Seek, SeekFrom};
use std::sync::Arc;

pub struct WavDecoder {
    reader: StreamReader,
    format: WavFormat,
    data_start: u64,
    position: u64,
    total_frames: u64,
}
impl WavDecoder {
    pub fn new(bytes: &[u8]) -> Result<Self, AudioError> {
        Self::from_source(StreamSource::Bytes(Arc::from(bytes)))
    }
    pub fn from_source(source: StreamSource) -> Result<Self, AudioError> {
        Self::from_configured_source(DecoderSource::new(source, ReadLimit::default()))
    }

    pub(crate) fn from_configured_source(source: DecoderSource) -> Result<Self, AudioError> {
        let mut reader = source.open()?;
        let (format, data_start, total_frames) = WavFormat::read(&mut reader)?;
        source.validate_format(format.sample_rate, format.channels)?;
        Ok(Self {
            reader,
            format,
            data_start,
            position: 0,
            total_frames,
        })
    }
}
impl AudioDecoder for WavDecoder {
    fn decode(&mut self, output: &mut [f32], max_frames: usize) -> Result<usize, AudioError> {
        let channels = usize::from(self.format.channels);
        let frames = max_frames
            .min(output.len() / channels)
            .min((self.total_frames - self.position) as usize);
        let samples = frames * channels;
        let width = self.format.bytes_per_sample;
        let mut bytes = [0u8; 4096];
        for output in output[..samples].chunks_mut(bytes.len() / width) {
            let input = &mut bytes[..output.len() * width];
            self.reader.read_exact(input).map_err(io_error)?;
            for (out, sample) in output.iter_mut().zip(input.chunks_exact(width)) {
                *out = self.format.sample(sample);
            }
        }
        self.position += frames as u64;
        Ok(frames)
    }
    fn seek(&mut self, sample_position: u64) -> Result<u64, AudioError> {
        let position = sample_position.min(self.total_frames);
        let offset = self.data_start
            + position * u64::from(self.format.channels) * self.format.bytes_per_sample as u64;
        self.reader
            .seek(SeekFrom::Start(offset))
            .map_err(io_error)?;
        self.position = position;
        Ok(position)
    }
    fn total_frames(&self) -> Option<u64> {
        Some(self.total_frames)
    }
    fn sample_rate(&self) -> u32 {
        self.format.sample_rate
    }
    fn channels(&self) -> u16 {
        self.format.channels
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
