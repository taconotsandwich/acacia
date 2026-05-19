use crate::clip::AudioClip;
use crate::error::AudioError;
use crate::stream::decoder::AudioDecoder;
use crate::stream::imported::parse_imported_audio;
use crate::{AudioClipLoadType, AudioCodec};
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use std::io::Cursor;
use std::sync::Arc;

pub struct WavDecoder {
    pub(crate) samples: Vec<f32>,
    position: usize,
    sample_rate: u32,
    channels: u16,
    total_frames: u64,
}

impl WavDecoder {
    pub fn new(bytes: &[u8]) -> Result<Self, AudioError> {
        let reader = hound::WavReader::new(Cursor::new(bytes))
            .map_err(|e| AudioError::Decode(e.to_string()))?;
        let spec = reader.spec();
        let sample_rate = spec.sample_rate;
        let channels = spec.channels;

        let samples: Vec<f32> = match spec.sample_format {
            hound::SampleFormat::Float => reader
                .into_samples::<f32>()
                .map(|s| s.map_err(|e| AudioError::Decode(e.to_string())))
                .collect::<Result<Vec<f32>, AudioError>>()?,
            hound::SampleFormat::Int => {
                let bits = spec.bits_per_sample;
                let max_val = (1u32 << (bits - 1)) as f32;
                reader
                    .into_samples::<i32>()
                    .map(|s| {
                        s.map(|v| v as f32 / max_val)
                            .map_err(|e| AudioError::Decode(e.to_string()))
                    })
                    .collect::<Result<Vec<f32>, AudioError>>()?
            }
        };

        let total_frames = samples.len() as u64 / channels as u64;

        Ok(Self {
            samples,
            position: 0,
            sample_rate,
            channels,
            total_frames,
        })
    }
}

impl AudioDecoder for WavDecoder {
    fn decode(&mut self, output: &mut [f32], max_frames: usize) -> usize {
        let channels = self.channels as usize;
        let remaining_samples = self.samples.len() - self.position;
        let remaining_frames = remaining_samples / channels;
        let frames_to_decode = max_frames.min(remaining_frames);
        let samples_to_copy = frames_to_decode * channels;
        let out_len = output.len().min(samples_to_copy);
        output[..out_len].copy_from_slice(&self.samples[self.position..self.position + out_len]);
        self.position += out_len;
        out_len / channels
    }

    fn seek(&mut self, sample_position: u64) -> Result<u64, AudioError> {
        let frame_pos = sample_position.min(self.total_frames);
        self.position = (frame_pos as usize) * self.channels as usize;
        Ok(frame_pos)
    }

    fn total_frames(&self) -> Option<u64> {
        Some(self.total_frames)
    }

    fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    fn channels(&self) -> u16 {
        self.channels
    }
}

pub struct WavLoader;

impl AssetLoader for WavLoader {
    type Asset = AudioClip;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<AudioClip, AssetError> {
        if let Some(imported) = parse_imported_audio(bytes) {
            let imported = imported.map_err(|e| AssetError::Deserialize(e.to_string()))?;
            if imported.codec != AudioCodec::Wav {
                return Err(AssetError::Deserialize(
                    "imported audio codec does not match WAV loader".to_string(),
                ));
            }
            let duration = imported.frames as f64 / imported.sample_rate as f64;
            return match imported.load_type {
                AudioClipLoadType::Buffer => {
                    decode_wav_clip(&imported.encoded, imported.sample_rate, imported.channels)
                }
                AudioClipLoadType::Streaming => Ok(AudioClip::streaming_encoded(
                    imported_audio_path(ctx, "wav"),
                    AudioCodec::Wav,
                    imported.encoded,
                    imported.sample_rate,
                    imported.channels,
                    imported.frames,
                    duration,
                )),
            };
        }

        decode_wav_clip(bytes, 0, 0)
    }

    fn extensions(&self) -> &[&str] {
        &["wav"]
    }
}

fn decode_wav_clip(
    bytes: &[u8],
    expected_sample_rate: u32,
    expected_channels: u16,
) -> Result<AudioClip, AssetError> {
    let decoder = WavDecoder::new(bytes).map_err(|e| AssetError::Deserialize(e.to_string()))?;
    let sample_rate = decoder.sample_rate;
    let channels = decoder.channels;
    if expected_sample_rate != 0 && expected_sample_rate != sample_rate {
        return Err(AssetError::Deserialize(
            "imported WAV sample rate metadata does not match payload".to_string(),
        ));
    }
    if expected_channels != 0 && expected_channels != channels {
        return Err(AssetError::Deserialize(
            "imported WAV channel metadata does not match payload".to_string(),
        ));
    }
    let total_frames = decoder.total_frames;
    let duration = total_frames as f64 / sample_rate as f64;
    Ok(AudioClip::buffered(
        Arc::from(decoder.samples.as_slice()),
        sample_rate,
        channels,
        total_frames,
        duration,
    ))
}

fn imported_audio_path(ctx: &LoadContext, extension: &str) -> std::path::PathBuf {
    let extension = ctx.extension.as_deref().unwrap_or(extension);
    std::path::PathBuf::from(format!("{}.{}", ctx.asset_id, extension))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stream::decoder::AudioDecoder;
    use crate::stream::imported::write_imported_audio_header;

    fn generate_wav_bytes(sample_rate: u32, channels: u16, frames: usize) -> Vec<u8> {
        let spec = hound::WavSpec {
            channels,
            sample_rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut cursor = std::io::Cursor::new(Vec::new());
        {
            let mut writer = hound::WavWriter::new(&mut cursor, spec).unwrap();
            for i in 0..(frames * channels as usize) {
                let t = i as f32 / sample_rate as f32;
                let sample = (t * 440.0 * 2.0 * std::f32::consts::PI).sin();
                writer.write_sample((sample * 32767.0) as i16).unwrap();
            }
            writer.finalize().unwrap();
        }
        cursor.into_inner()
    }

    #[test]
    fn decode_sine_wav() {
        let bytes = generate_wav_bytes(44100, 2, 1024);
        let decoder = WavDecoder::new(&bytes).expect("should decode valid WAV");
        assert_eq!(decoder.sample_rate(), 44100);
        assert_eq!(decoder.channels(), 2);
    }

    #[test]
    fn decode_frames_count() {
        let frames = 512;
        let channels = 1u16;
        let bytes = generate_wav_bytes(44100, channels, frames);
        let decoder = WavDecoder::new(&bytes).expect("should decode valid WAV");
        assert_eq!(decoder.total_frames(), Some(frames as u64));
    }

    #[test]
    fn wav_loader_from_bytes() {
        let bytes = generate_wav_bytes(22050, 1, 256);
        let loader = WavLoader;
        let mut ctx = LoadContext::new(acacia_core::AssetId::new());
        let clip = loader
            .load(&bytes, &mut ctx)
            .expect("should load AudioClip");
        assert_eq!(clip.sample_rate, 22050);
        assert_eq!(clip.channels, 1);
        assert_eq!(clip.frames, 256);
    }

    #[test]
    fn wav_loader_reads_imported_streaming_metadata() {
        let source = generate_wav_bytes(48000, 2, 512);
        let mut bytes = Vec::new();
        write_imported_audio_header(
            AudioCodec::Wav,
            AudioClipLoadType::Streaming,
            48000,
            2,
            512,
            source.len(),
            &mut bytes,
        )
        .unwrap();
        bytes.extend_from_slice(&source);
        let loader = WavLoader;
        let mut ctx = LoadContext::new(acacia_core::AssetId::new());
        ctx.extension = Some("wav".to_string());

        let clip = loader
            .load(&bytes, &mut ctx)
            .expect("should load imported streaming AudioClip");

        assert_eq!(clip.load_type, AudioClipLoadType::Streaming);
        assert_eq!(clip.sample_rate, 48000);
        assert_eq!(clip.channels, 2);
        assert_eq!(clip.frames, 512);
        match clip.data {
            crate::AudioClipData::Streaming { encoded, .. } => {
                assert_eq!(encoded.unwrap().as_ref(), source.as_slice());
            }
            crate::AudioClipData::Buffer(_) => panic!("expected streaming data"),
        }
    }

    #[test]
    fn invalid_bytes_error() {
        let garbage = b"this is not a wav file at all";
        let result = WavDecoder::new(garbage);
        assert!(result.is_err());
    }

    #[test]
    fn wav_loader_extensions() {
        let loader = WavLoader;
        assert_eq!(loader.extensions(), &["wav"]);
    }
}
