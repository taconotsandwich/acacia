pub mod buffered;
pub mod buffers;
pub mod decoder;
pub mod imported;
pub mod io;
mod mp3;
#[cfg(feature = "opus")]
pub mod opus;
pub mod probe;
#[cfg(feature = "qoa")]
pub mod qoa;
pub mod source;
#[cfg(any(feature = "flac", feature = "mp3"))]
pub mod symphonia;
#[cfg(feature = "vorbis")]
pub mod vorbis;
#[cfg(feature = "wav")]
pub mod wav;
pub(crate) use acacia_audio_core::wav_format;

pub(crate) use acacia_audio_core::error::decode_error;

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

    use crate::stream::decoder::{AudioDecoder, open_bytes};
    use crate::stream::imported::parse_imported_audio;
    use acacia_audio_core::clip::AudioClip;
    use acacia_audio_core::error::AudioError;
    use acacia_audio_core::{AudioClipLoadType, AudioCodec};

    /// The `AssetLoader::load` body shared by the encoded audio loaders:
    /// an imported clip is either decoded whole or handed over still encoded
    /// for streaming; raw bytes are decoded whole. The catalog picks a loader
    /// by the source's extension and a conversion profile may have changed the
    /// codec since, so an imported clip's header decides its codec, not `codec`.
    pub(crate) fn load_clip<D: AudioDecoder>(
        bytes: &[u8],
        ctx: &LoadContext,
        codec: AudioCodec,
        name: &str,
        extension: &str,
        open: impl Fn(&[u8]) -> Result<D, AudioError>,
    ) -> Result<AudioClip, AssetError> {
        let imported = parse_imported_audio(bytes)
            .transpose()
            .map_err(|e| AssetError::Deserialize(e.to_string()))?;
        let loader_codec = codec;
        let codec = imported.as_ref().map_or(codec, |imported| imported.codec);
        let open = |bytes: &[u8]| -> Result<Box<dyn AudioDecoder>, AudioError> {
            if codec == loader_codec {
                Ok(Box::new(open(bytes)?))
            } else {
                open_bytes(codec, bytes)
            }
        };
        let clip = match imported.as_ref() {
            None => decode_clip(bytes, 0, 0, name, open),
            Some(imported) if imported.load_type == AudioClipLoadType::Buffer => decode_clip(
                &imported.encoded,
                imported.sample_rate,
                imported.channels,
                name,
                open,
            ),
            Some(imported) => Ok(AudioClip::streaming_encoded(
                imported_audio_path(ctx, extension),
                codec,
                Arc::clone(&imported.encoded),
                imported.sample_rate,
                imported.channels,
                imported.frames,
                imported.frames as f64 / f64::from(imported.sample_rate),
            )),
        }?;
        #[cfg(feature = "wav")]
        let clip = {
            let mut clip = clip;
            if codec == AudioCodec::Wav {
                let payload = imported
                    .as_ref()
                    .map_or(bytes, |imported| &imported.encoded);
                clip.metadata = Arc::new(
                    acacia_audio_core::AudioClipMetadata::from_wav(payload, clip.frames)
                        .map_err(|e| AssetError::Deserialize(e.to_string()))?,
                );
            }
            clip
        };
        let clip = if let Some(format) = imported.as_ref().and_then(|value| value.ambisonic_format)
        {
            clip.with_ambisonic_format(Some(format))
                .map_err(|error| AssetError::Deserialize(error.to_string()))?
        } else {
            clip
        };
        Ok(clip)
    }

    fn decode_clip(
        bytes: &[u8],
        expected_sample_rate: u32,
        expected_channels: u16,
        name: &str,
        open: impl Fn(&[u8]) -> Result<Box<dyn AudioDecoder>, AudioError>,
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
        super::buffered::decode_buffered(decoder.as_mut(), None, Default::default())
            .map_err(|error| AssetError::Deserialize(error.to_string()))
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

#[cfg(all(test, feature = "wav"))]
#[path = "../tests/stream/wav_metadata.rs"]
mod wav_metadata_tests;
