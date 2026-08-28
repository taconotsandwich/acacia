use std::fs;
use std::io::Cursor;
use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, Importer, ImporterMetadata, ImporterSettingField, ImporterSettingType,
    ImporterSettingValue, ImporterSettings, ImporterSettingsSchema,
};
use acacia_audio::stream::imported::write_imported_audio_header;
use acacia_audio::{AudioClipLoadType, AudioCodec};
use serde::Deserialize;

pub const DEFAULT_STREAMING_THRESHOLD_SECONDS: f64 = 2.0;

pub fn audio_import_settings_schema() -> ImporterSettingsSchema {
    ImporterSettingsSchema::new([
        (
            "load_type",
            ImporterSettingField::new(
                ImporterSettingType::Choice {
                    values: ["auto", "buffer", "streaming"]
                        .into_iter()
                        .map(str::to_string)
                        .collect(),
                },
                ImporterSettingValue::String("auto".to_string()),
            )
            .expect("audio load-type setting must be valid"),
        ),
        (
            "streaming_threshold_seconds",
            ImporterSettingField::new(
                ImporterSettingType::Float {
                    minimum: Some(0.0),
                    maximum: None,
                },
                ImporterSettingValue::Float(DEFAULT_STREAMING_THRESHOLD_SECONDS),
            )
            .expect("audio streaming-threshold setting must be valid"),
        ),
    ])
    .expect("audio importer settings schema must be valid")
}

/// Supported audio source formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AudioFormat {
    Wav = 0,
    Ogg = 1,
}

impl AudioFormat {
    fn codec(self) -> AudioCodec {
        match self {
            AudioFormat::Wav => AudioCodec::Wav,
            AudioFormat::Ogg => AudioCodec::Vorbis,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioImportSettings {
    pub load_type: AudioImportLoadType,
    pub streaming_threshold_seconds: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AudioImportLoadType {
    Auto,
    Buffer,
    Streaming,
}

fn decode_audio_settings(
    settings: &ImporterSettings,
) -> Result<AudioImportSettings, AssetRegistryError> {
    audio_import_settings_schema()
        .validate(settings)
        .map_err(|error| {
            AssetRegistryError::Import(format!("invalid audio importer settings: {error}"))
        })?;
    acacia_binary::from_value(settings.clone().into()).map_err(|error| {
        AssetRegistryError::Import(format!("invalid audio importer settings: {error}"))
    })
}

#[derive(Debug, Clone, Copy)]
struct AudioMetadata {
    sample_rate: u32,
    channels: u16,
    frames: u64,
}

impl AudioMetadata {
    fn duration_seconds(self) -> Option<f64> {
        if self.sample_rate == 0 {
            None
        } else {
            Some(self.frames as f64 / self.sample_rate as f64)
        }
    }
}

/// Importer for audio files (WAV, OGG).
///
/// Copies the source audio data to the cache wrapped in a thin engine header
/// that records the original format. Full transcoding (e.g., WAV -> Opus) is
/// deferred to a future pass.
pub struct AudioImporter;

impl Importer for AudioImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "audio",
            "v1",
            "acacia-audio",
            ["wav", "ogg"],
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        audio_import_settings_schema()
    }

    fn analyze(
        &self,
        request: &ImportAnalyzeRequest,
    ) -> Result<ImportAnalysis, AssetRegistryError> {
        decode_audio_settings(request.settings())?;
        Ok(ImportAnalysis::new(self.metadata().algorithm_version)?)
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(ctx.source_path());
        let ext = source
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();

        let format = match ext.as_str() {
            "wav" => AudioFormat::Wav,
            "ogg" => AudioFormat::Ogg,
            _ => {
                return Err(AssetRegistryError::Import(format!(
                    "unsupported audio extension: {}",
                    ext
                )));
            }
        };

        let source_bytes = fs::read(source)?;

        if source_bytes.is_empty() {
            return Err(AssetRegistryError::Import(
                "audio file is empty".to_string(),
            ));
        }

        let metadata = read_audio_metadata(format, &source_bytes)?;
        let settings = decode_audio_settings(ctx.settings())?;
        let load_type = match settings.load_type {
            AudioImportLoadType::Auto => {
                if metadata
                    .duration_seconds()
                    .is_some_and(|duration| duration > settings.streaming_threshold_seconds)
                {
                    AudioClipLoadType::Streaming
                } else {
                    AudioClipLoadType::Buffer
                }
            }
            AudioImportLoadType::Buffer => AudioClipLoadType::Buffer,
            AudioImportLoadType::Streaming => AudioClipLoadType::Streaming,
        };

        // Write engine-native audio format into the normal imported cache:
        //   [4] magic "AAUD"
        //   [4] version (u32 LE)
        //   [4] codec id (u32 LE)
        //   [4] load type (u32 LE)
        //   [4] sample rate (u32 LE)
        //   [4] channel count (u32 LE)
        //   [8] frame count (u64 LE)
        //   [4] data length (u32 LE)
        //   [N] original encoded audio data
        //
        // The pipeline keys the cache directory by exact target, so we
        // route through `ctx.cache_path` to land in the correct subdirectory.
        let output_path_str = ctx.output_path(ctx.asset_id());
        let output_path = Path::new(&output_path_str).to_path_buf();
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let mut data: Vec<u8> = Vec::with_capacity(36 + source_bytes.len());
        write_imported_audio_header(
            format.codec(),
            load_type,
            metadata.sample_rate,
            metadata.channels,
            metadata.frames,
            source_bytes.len(),
            &mut data,
        )
        .map_err(|err| AssetRegistryError::Import(err.to_string()))?;
        data.extend_from_slice(&source_bytes);

        fs::write(&output_path, &data)?;
        Ok(ImportResult::single(
            ctx.asset_id(),
            <acacia_audio::AudioClip as acacia_core::Asset>::TYPE_NAME,
            output_path.to_string_lossy().to_string(),
            ctx.asset_dependencies()
                .iter()
                .map(acacia_asset::ImportAssetDependency::asset_id)
                .collect(),
        ))
    }
}

fn read_audio_metadata(
    format: AudioFormat,
    bytes: &[u8],
) -> Result<AudioMetadata, AssetRegistryError> {
    match format {
        AudioFormat::Wav => read_wav_metadata(bytes),
        AudioFormat::Ogg => read_ogg_metadata(bytes),
    }
}

fn read_wav_metadata(bytes: &[u8]) -> Result<AudioMetadata, AssetRegistryError> {
    let reader = hound::WavReader::new(Cursor::new(bytes))
        .map_err(|err| AssetRegistryError::Import(format!("failed to inspect WAV audio: {err}")))?;
    let spec = reader.spec();
    Ok(AudioMetadata {
        sample_rate: spec.sample_rate,
        channels: spec.channels,
        frames: u64::from(reader.duration()),
    })
}

fn read_ogg_metadata(bytes: &[u8]) -> Result<AudioMetadata, AssetRegistryError> {
    let cursor = Cursor::new(bytes.to_vec());
    let mut reader = lewton::inside_ogg::OggStreamReader::new(cursor).map_err(|err| {
        AssetRegistryError::Import(format!("failed to inspect Ogg Vorbis audio: {err}"))
    })?;
    let sample_rate = reader.ident_hdr.audio_sample_rate;
    let channels = u16::from(reader.ident_hdr.audio_channels);
    let mut samples = 0u64;
    while let Some(packet) = reader.read_dec_packet_itl().map_err(|err| {
        AssetRegistryError::Import(format!("failed to inspect Ogg Vorbis audio: {err}"))
    })? {
        samples += packet.len() as u64;
    }
    Ok(AudioMetadata {
        sample_rate,
        channels,
        frames: samples / u64::from(channels.max(1)),
    })
}

#[cfg(test)]
#[path = "tests/audio_importer/mod.rs"]
mod tests;
