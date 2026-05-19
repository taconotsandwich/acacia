use crate::clip::AudioClip;
use crate::error::AudioError;
use crate::stream::decoder::AudioDecoder;
use crate::stream::imported::parse_imported_audio;
use crate::{AudioClipLoadType, AudioCodec};
use acacia_loader::{AssetError, AssetLoader, LoadContext};
use std::io::Cursor;
use std::sync::Arc;

pub struct VorbisDecoder {
    pub(crate) samples: Vec<f32>,
    position: usize,
    sample_rate: u32,
    channels: u16,
    total_frames: u64,
}

impl VorbisDecoder {
    pub fn new(bytes: &[u8]) -> Result<Self, AudioError> {
        let cursor = Cursor::new(bytes.to_vec());
        let mut reader = lewton::inside_ogg::OggStreamReader::new(cursor)
            .map_err(|e| AudioError::Decode(e.to_string()))?;

        let sample_rate = reader.ident_hdr.audio_sample_rate;
        let channels = reader.ident_hdr.audio_channels;

        let mut all_samples = Vec::new();
        while let Some(packet) = reader
            .read_dec_packet_itl()
            .map_err(|e| AudioError::Decode(e.to_string()))?
        {
            for sample in &packet {
                all_samples.push(*sample as f32 / 32768.0);
            }
        }

        let total_frames = if channels > 0 {
            all_samples.len() as u64 / channels as u64
        } else {
            0
        };

        Ok(Self {
            samples: all_samples,
            position: 0,
            sample_rate,
            channels: channels as u16,
            total_frames,
        })
    }
}

impl AudioDecoder for VorbisDecoder {
    fn decode(&mut self, output: &mut [f32], max_frames: usize) -> usize {
        let channels = self.channels as usize;
        if channels == 0 {
            return 0;
        }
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

pub struct VorbisLoader;

impl AssetLoader for VorbisLoader {
    type Asset = AudioClip;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<AudioClip, AssetError> {
        if let Some(imported) = parse_imported_audio(bytes) {
            let imported = imported.map_err(|e| AssetError::Deserialize(e.to_string()))?;
            if imported.codec != AudioCodec::Vorbis {
                return Err(AssetError::Deserialize(
                    "imported audio codec does not match Vorbis loader".to_string(),
                ));
            }
            let duration = imported.frames as f64 / imported.sample_rate as f64;
            return match imported.load_type {
                AudioClipLoadType::Buffer => {
                    decode_vorbis_clip(&imported.encoded, imported.sample_rate, imported.channels)
                }
                AudioClipLoadType::Streaming => Ok(AudioClip::streaming_encoded(
                    imported_audio_path(ctx, "ogg"),
                    AudioCodec::Vorbis,
                    imported.encoded,
                    imported.sample_rate,
                    imported.channels,
                    imported.frames,
                    duration,
                )),
            };
        }

        decode_vorbis_clip(bytes, 0, 0)
    }

    fn extensions(&self) -> &[&str] {
        &["ogg"]
    }
}

fn decode_vorbis_clip(
    bytes: &[u8],
    expected_sample_rate: u32,
    expected_channels: u16,
) -> Result<AudioClip, AssetError> {
    let decoder = VorbisDecoder::new(bytes).map_err(|e| AssetError::Deserialize(e.to_string()))?;
    let sample_rate = decoder.sample_rate;
    let channels = decoder.channels;
    if expected_sample_rate != 0 && expected_sample_rate != sample_rate {
        return Err(AssetError::Deserialize(
            "imported Vorbis sample rate metadata does not match payload".to_string(),
        ));
    }
    if expected_channels != 0 && expected_channels != channels {
        return Err(AssetError::Deserialize(
            "imported Vorbis channel metadata does not match payload".to_string(),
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

    #[test]
    fn invalid_bytes_error() {
        let garbage = b"this is not an ogg vorbis file at all";
        let result = VorbisDecoder::new(garbage);
        assert!(result.is_err());
    }

    #[test]
    fn vorbis_loader_extensions() {
        let loader = VorbisLoader;
        assert_eq!(loader.extensions(), &["ogg"]);
    }
}
