use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportExecuteRequest, ImportResult,
    ImportStage, Importer, ImporterMetadata, ImporterSettingField, ImporterSettingType,
    ImporterSettingValue, ImporterSettings, ImporterSettingsSchema,
};
use acacia_audio_codec::stream::imported::write_imported_audio_header;
use acacia_audio_codec::stream::probe::{AudioProbe, probe};
use acacia_audio_core::clip::{AudioClipLoadType, AudioCodec};
use serde::Deserialize;

mod convert;
mod encode;
mod qoa;
mod resample;

pub const DEFAULT_STREAMING_THRESHOLD_SECONDS: f64 = 2.0;

pub fn audio_import_settings_schema() -> ImporterSettingsSchema {
    ImporterSettingsSchema::new([
        (
            "ambisonic_format",
            ImporterSettingField::new(
                ImporterSettingType::Choice {
                    values: ["auto", "none", "ambix", "fuma"]
                        .into_iter()
                        .map(str::to_string)
                        .collect(),
                },
                ImporterSettingValue::String("auto".to_string()),
            )
            .expect("ambisonic format setting must be valid"),
        ),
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
            "conversion_profile",
            ImporterSettingField::new(
                ImporterSettingType::Optional {
                    value: Box::new(ImporterSettingType::String),
                    default: ImporterSettingValue::String(String::new()),
                },
                ImporterSettingValue::String(String::new()),
            )
            .expect("audio conversion-profile setting must be valid"),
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
    Flac = 2,
    Opus = 3,
    Qoa = 4,
    Mp3 = 5,
}

impl AudioFormat {
    fn accepts(self, codec: AudioCodec) -> bool {
        matches!(
            (self, codec),
            (AudioFormat::Wav, AudioCodec::Wav)
                | (AudioFormat::Ogg, AudioCodec::Vorbis | AudioCodec::Opus)
                | (AudioFormat::Flac, AudioCodec::Flac)
                | (AudioFormat::Opus, AudioCodec::Opus)
                | (AudioFormat::Qoa, AudioCodec::Qoa)
                | (AudioFormat::Mp3, AudioCodec::Mp3)
        )
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AudioImportSettings {
    pub ambisonic_format: AudioImportAmbisonic,
    pub load_type: AudioImportLoadType,
    pub streaming_threshold_seconds: f64,
    /// An `AudioConversionProfile` document, by path from the asset root. Empty
    /// keeps the source's encoded bytes.
    #[serde(default)]
    pub conversion_profile: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AudioImportAmbisonic {
    Auto,
    None,
    Ambix,
    Fuma,
}

impl AudioImportAmbisonic {
    fn resolve(self, source: &Path) -> Option<acacia_audio_core::channels::AmbisonicFormat> {
        use acacia_audio_core::channels::AmbisonicFormat;
        match self {
            Self::None => None,
            Self::Ambix => Some(AmbisonicFormat::Ambix),
            Self::Fuma => Some(AmbisonicFormat::Fuma),
            Self::Auto => {
                let stem = source.file_stem()?.to_str()?.to_ascii_lowercase();
                if stem.ends_with("_ambix") {
                    Some(AmbisonicFormat::Ambix)
                } else if stem.ends_with("_fuma") {
                    Some(AmbisonicFormat::Fuma)
                } else {
                    None
                }
            }
        }
    }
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

/// Importer for audio files (WAV, Ogg Vorbis/Opus, FLAC, Opus, QOA, and MP3).
///
/// Copies the source audio data to the cache wrapped in a thin engine header
/// that records its format, or, when its settings name a conversion profile,
/// the source decoded and encoded again as that profile says.
pub struct AudioImporter;

impl Importer for AudioImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "audio",
            "2",
            "acacia-audio",
            ["wav", "ogg", "flac", "opus", "qoa", "mp3"],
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
        let settings = decode_audio_settings(request.settings())?;
        let analysis = ImportAnalysis::new(self.metadata().algorithm_version)?;
        if settings.conversion_profile.is_empty() {
            return Ok(analysis);
        }
        let profile = convert::profile_path(
            Path::new(request.asset_root()),
            &settings.conversion_profile,
        )?;
        Ok(analysis.with_source_inputs(vec![profile])?)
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
            "flac" => AudioFormat::Flac,
            "opus" => AudioFormat::Opus,
            "qoa" => AudioFormat::Qoa,
            "mp3" => AudioFormat::Mp3,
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
        let (audio_bytes, metadata) = if settings.conversion_profile.is_empty() {
            (source_bytes, metadata)
        } else {
            let profile =
                convert::profile_path(Path::new(ctx.asset_root()), &settings.conversion_profile)?;
            convert::convert(
                &source_bytes,
                metadata.codec,
                &profile,
                ctx.target().platform(),
            )?
        };
        let frames = metadata.total_frames.ok_or_else(|| {
            AssetRegistryError::Import("audio file does not declare its frame count".to_string())
        })?;
        let ambisonic_format = settings.ambisonic_format.resolve(source);
        if ambisonic_format.is_some() && metadata.channels != 4 {
            return Err(AssetRegistryError::Import(
                "ambisonic audio requires four channels".into(),
            ));
        }
        let load_type = match settings.load_type {
            AudioImportLoadType::Auto => {
                let duration = frames as f64 / f64::from(metadata.sample_rate);
                if duration > settings.streaming_threshold_seconds {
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
        //   [4] soundfield format (0 ordinary, 1 Ambix, 2 FuMa)
        //   [N] encoded audio data, the source's own unless a profile converted it
        //
        // The pipeline keys the cache directory by exact target, so we
        // route through `ctx.cache_path` to land in the correct subdirectory.
        let output_path_str = ctx.output_path(ctx.asset_id());
        let output_path = Path::new(&output_path_str).to_path_buf();
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let mut data: Vec<u8> = Vec::with_capacity(
            acacia_audio_codec::stream::imported::IMPORTED_AUDIO_HEADER_LEN + audio_bytes.len(),
        );
        write_imported_audio_header(
            metadata.codec,
            load_type,
            metadata.sample_rate,
            metadata.channels,
            frames,
            audio_bytes.len(),
            ambisonic_format,
            &mut data,
        )
        .map_err(|err| AssetRegistryError::Import(err.to_string()))?;
        data.extend_from_slice(&audio_bytes);

        fs::write(&output_path, &data)?;
        Ok(ImportResult::single(
            ctx.asset_id(),
            <acacia_audio_core::clip::AudioClip as acacia_core::Asset>::TYPE_NAME,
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
) -> Result<AudioProbe, AssetRegistryError> {
    let metadata = probe(bytes)
        .map_err(|error| AssetRegistryError::Import(format!("failed to inspect audio: {error}")))?;
    if !format.accepts(metadata.codec) {
        return Err(AssetRegistryError::Import(format!(
            "audio payload codec {:?} does not match its file extension",
            metadata.codec
        )));
    }
    Ok(metadata)
}

#[cfg(test)]
#[path = "tests/audio_importer/mod.rs"]
mod tests;
