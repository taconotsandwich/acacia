//! Applies an `AudioConversionProfile` to a clip: decode through the runtime's
//! own decoders, fit the channels and rate, then encode to the profile's codec.

use std::fs;
use std::path::{Component, Path, PathBuf};

use acacia_asset::AssetRegistryError;
use acacia_audio_codec::stream::decoder::{AudioDecoder, open_bytes};
use acacia_audio_codec::stream::opus::OUTPUT_SAMPLE_RATE;
use acacia_audio_codec::stream::probe::{AudioProbe, probe};
use acacia_audio_core::AudioError;
use acacia_audio_core::clip::AudioCodec;
use acacia_audio_core::{channels::ChannelMixMatrix, channels::SpeakerLayout};
use acacia_audio_event_model::schema::{AudioConversionProfile, AudioConversionSettings};
use acacia_core::Asset;
use serde::Deserialize;

use super::{encode, resample};

const DECODE_BLOCK_FRAMES: usize = 4_096;

fn conversion_error(message: impl std::fmt::Display) -> AssetRegistryError {
    AssetRegistryError::Import(format!("audio conversion failed: {message}"))
}

/// The source file a clip's `conversion_profile` setting names, relative to the
/// asset root. It is a source input of the clip, so editing it reimports.
pub(super) fn profile_path(
    asset_root: &Path,
    reference: &str,
) -> Result<PathBuf, AssetRegistryError> {
    let relative = Path::new(reference);
    if !relative
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
    {
        return Err(conversion_error(format!(
            "conversion profile '{reference}' must be a path inside the asset root"
        )));
    }
    Ok(asset_root.join(relative))
}

fn read_profile(path: &Path) -> Result<AudioConversionProfile, AssetRegistryError> {
    #[derive(Deserialize)]
    struct DocumentType {
        #[serde(rename = "type")]
        type_name: String,
    }

    let text = fs::read_to_string(path).map_err(|error| {
        conversion_error(format!(
            "cannot read conversion profile '{}': {error}",
            path.display()
        ))
    })?;
    let parse_error = |error: toml::de::Error| {
        conversion_error(format!(
            "cannot parse conversion profile '{}': {error}",
            path.display()
        ))
    };
    let document: DocumentType = toml::from_str(&text).map_err(parse_error)?;
    if document.type_name != AudioConversionProfile::TYPE_NAME {
        return Err(conversion_error(format!(
            "'{}' is a {}, not a conversion profile",
            path.display(),
            document.type_name
        )));
    }
    let profile: AudioConversionProfile = toml::from_str(&text).map_err(parse_error)?;
    profile.validate().map_err(|error| {
        conversion_error(format!(
            "invalid conversion profile '{}': {error}",
            path.display()
        ))
    })?;
    Ok(profile)
}

/// The clip's bytes encoded as the profile at `profile_file` says for `target`,
/// with what `probe` reads back from them. Nothing is written here, so a failure
/// at any stage leaves the previous artifact alone.
pub(super) fn convert(
    source: &[u8],
    source_codec: AudioCodec,
    profile_file: &Path,
    target: &str,
) -> Result<(Vec<u8>, AudioProbe), AssetRegistryError> {
    let profile = read_profile(profile_file)?;
    let settings = profile.settings_for(target);
    let encoded = convert_bytes(source, source_codec, settings).map_err(conversion_error)?;
    let metadata = probe(&encoded).map_err(conversion_error)?;
    if metadata.codec != settings.codec {
        return Err(conversion_error(format!(
            "the {:?} encoder wrote {:?}",
            settings.codec, metadata.codec
        )));
    }
    Ok((encoded, metadata))
}

fn convert_bytes(
    source: &[u8],
    source_codec: AudioCodec,
    settings: &AudioConversionSettings,
) -> Result<Vec<u8>, String> {
    let mut decoder = open_bytes(source_codec, source).map_err(|error| error.to_string())?;
    let (source_channels, source_rate) = (decoder.channels(), decoder.sample_rate());
    let channels = settings.channels.unwrap_or(source_channels);
    let rate = output_rate(settings, source_rate);
    // Absent settings resolved against this source can still be out of range.
    let settings = AudioConversionSettings {
        channels: Some(channels),
        sample_rate: Some(rate),
        ..*settings
    };
    settings.validate().map_err(|error| error.to_string())?;

    let pcm = decode_all(decoder.as_mut()).map_err(|error| error.to_string())?;
    let pcm = remix(pcm, source_channels, channels).map_err(|error| error.to_string())?;
    let pcm = resample::resample(pcm, usize::from(channels), source_rate, rate);
    if pcm.is_empty() {
        return Err("the source has no audio frames".into());
    }
    encode::encode(settings.codec, settings.quality, &pcm, channels, rate)
}

/// Absent means the source's rate, except that Opus only runs at its own set,
/// so a source outside the set encodes at the rate Opus always decodes at.
fn output_rate(settings: &AudioConversionSettings, source_rate: u32) -> u32 {
    match settings.sample_rate {
        Some(rate) => rate,
        None if settings.codec == AudioCodec::Opus
            && !AudioConversionSettings::OPUS_SAMPLE_RATES.contains(&source_rate) =>
        {
            OUTPUT_SAMPLE_RATE
        }
        None => source_rate,
    }
}

fn decode_all(decoder: &mut dyn AudioDecoder) -> Result<Vec<f32>, AudioError> {
    let width = usize::from(decoder.channels());
    let mut block = vec![0.0; DECODE_BLOCK_FRAMES * width];
    let mut pcm = Vec::new();
    loop {
        let frames = decoder.decode(&mut block, DECODE_BLOCK_FRAMES)?;
        if frames == 0 {
            return Ok(pcm);
        }
        pcm.extend_from_slice(&block[..frames * width]);
    }
}

/// The runtime's own channel mix, so a converted clip sounds as it would have
/// if the mixer had folded it down at playback.
fn remix(pcm: Vec<f32>, from: u16, to: u16) -> Result<Vec<f32>, AudioError> {
    if from == to {
        return Ok(pcm);
    }
    let matrix = ChannelMixMatrix::for_layouts(
        &SpeakerLayout::for_channels(from)?,
        &SpeakerLayout::for_channels(to)?,
    );
    let frames = pcm.len() / usize::from(from);
    let mut output = vec![0.0; frames * usize::from(to)];
    matrix.process(&pcm, &mut output)?;
    Ok(output)
}
