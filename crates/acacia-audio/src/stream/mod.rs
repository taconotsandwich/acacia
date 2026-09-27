pub(crate) mod buffers;
pub mod decoder;
pub mod imported;
mod mp3;
#[cfg(feature = "opus")]
pub mod opus;
pub mod probe;
#[cfg(feature = "qoa")]
pub mod qoa;
mod refill;
pub(crate) mod set;
pub mod source;
#[cfg(any(feature = "flac", feature = "mp3"))]
pub mod symphonia;
#[cfg(feature = "vorbis")]
pub mod vorbis;
#[cfg(feature = "wav")]
pub mod wav;
pub(crate) mod worker;

pub(crate) fn decode_error(message: &str) -> crate::error::AudioError {
    crate::error::AudioError::Decode(message.to_string())
}

#[cfg(any(
    feature = "wav",
    feature = "vorbis",
    feature = "flac",
    feature = "mp3",
    feature = "opus",
    feature = "qoa"
))]
mod clip_loader {
    use std::path::PathBuf;
    use std::sync::Arc;

    use acacia_loader::{AssetError, LoadContext};

    use crate::clip::AudioClip;
    use crate::error::AudioError;
    use crate::stream::decoder::AudioDecoder;
    use crate::stream::imported::parse_imported_audio;
    use crate::{AudioClipLoadType, AudioCodec};

    const DECODE_CHUNK_FRAMES: usize = 4096;

    /// The `AssetLoader::load` body shared by the encoded audio loaders:
    /// an imported clip is checked against `codec` and either decoded whole or
    /// handed over still encoded for streaming; raw bytes are decoded whole.
    pub(crate) fn load_clip<D: AudioDecoder>(
        bytes: &[u8],
        ctx: &LoadContext,
        codec: AudioCodec,
        name: &str,
        extension: &str,
        open: impl Fn(&[u8]) -> Result<D, AudioError>,
    ) -> Result<AudioClip, AssetError> {
        let Some(imported) = parse_imported_audio(bytes) else {
            return decode_clip(bytes, 0, 0, name, open);
        };
        let imported = imported.map_err(|e| AssetError::Deserialize(e.to_string()))?;
        if imported.codec != codec {
            return Err(AssetError::Deserialize(format!(
                "imported audio codec does not match {name} loader"
            )));
        }
        let duration = imported.frames as f64 / f64::from(imported.sample_rate);
        match imported.load_type {
            AudioClipLoadType::Buffer => decode_clip(
                &imported.encoded,
                imported.sample_rate,
                imported.channels,
                name,
                open,
            ),
            AudioClipLoadType::Streaming => Ok(AudioClip::streaming_encoded(
                imported_audio_path(ctx, extension),
                codec,
                imported.encoded,
                imported.sample_rate,
                imported.channels,
                imported.frames,
                duration,
            )),
        }
    }

    fn decode_clip<D: AudioDecoder>(
        bytes: &[u8],
        expected_sample_rate: u32,
        expected_channels: u16,
        name: &str,
        open: impl Fn(&[u8]) -> Result<D, AudioError>,
    ) -> Result<AudioClip, AssetError> {
        let mut decoder = open(bytes).map_err(|e| AssetError::Deserialize(e.to_string()))?;
        let sample_rate = decoder.sample_rate();
        let channels = decoder.channels();
        if sample_rate == 0 || channels == 0 {
            return Err(AssetError::Deserialize(format!(
                "{name} stream has no sample rate or channels"
            )));
        }
        if expected_sample_rate != 0 && expected_sample_rate != sample_rate {
            return Err(AssetError::Deserialize(format!(
                "imported {name} sample rate metadata does not match payload"
            )));
        }
        if expected_channels != 0 && expected_channels != channels {
            return Err(AssetError::Deserialize(format!(
                "imported {name} channel metadata does not match payload"
            )));
        }
        let channel_count = usize::from(channels);
        let mut samples = Vec::new();
        let mut chunk = vec![0.0; DECODE_CHUNK_FRAMES * channel_count];
        loop {
            let frames = decoder
                .decode(&mut chunk, DECODE_CHUNK_FRAMES)
                .map_err(|error| AssetError::Deserialize(error.to_string()))?;
            if frames == 0 {
                break;
            }
            samples.extend_from_slice(&chunk[..frames * channel_count]);
        }
        let total_frames = (samples.len() / channel_count) as u64;
        let duration = total_frames as f64 / f64::from(sample_rate);
        Ok(AudioClip::buffered(
            Arc::from(samples),
            sample_rate,
            channels,
            total_frames,
            duration,
        ))
    }

    fn imported_audio_path(ctx: &LoadContext, extension: &str) -> PathBuf {
        let extension = ctx.extension.as_deref().unwrap_or(extension);
        PathBuf::from(format!("{}.{}", ctx.asset_id, extension))
    }
}

#[cfg(any(
    feature = "wav",
    feature = "vorbis",
    feature = "flac",
    feature = "mp3",
    feature = "opus",
    feature = "qoa"
))]
pub(crate) use clip_loader::load_clip;
