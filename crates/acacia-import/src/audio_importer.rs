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

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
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
mod tests {
    use super::*;
    use acacia_core::AssetId;

    fn settings(load_type: &str, streaming_threshold_seconds: f64) -> ImporterSettings {
        ImporterSettings::new([
            (
                "load_type",
                ImporterSettingValue::String(load_type.to_string()),
            ),
            (
                "streaming_threshold_seconds",
                ImporterSettingValue::Float(streaming_threshold_seconds),
            ),
        ])
        .expect("valid audio settings")
    }

    fn default_settings() -> ImporterSettings {
        audio_import_settings_schema().defaults()
    }

    fn make_temp_dir() -> std::path::PathBuf {
        let id = AssetId::new();
        let dir = std::env::temp_dir().join(format!("acacia-audio-test-{}", id));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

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
            for _ in 0..(frames * channels as usize) {
                writer.write_sample(0i16).unwrap();
            }
            writer.finalize().unwrap();
        }
        cursor.into_inner()
    }

    #[test]
    fn extensions_contains_wav_and_ogg() {
        let importer = AudioImporter;
        let exts = importer.metadata().extensions;
        assert!(exts.iter().any(|extension| extension == "wav"));
        assert!(exts.iter().any(|extension| extension == "ogg"));
    }

    #[test]
    fn catalog_defaults_select_duration_based_loading() {
        let schema = audio_import_settings_schema();
        let defaults = schema.defaults();

        schema.validate(&defaults).unwrap();
        assert_eq!(
            defaults.get("load_type"),
            Some(&ImporterSettingValue::String("auto".to_string()))
        );
        assert_eq!(
            defaults.get("streaming_threshold_seconds"),
            Some(&ImporterSettingValue::Float(
                DEFAULT_STREAMING_THRESHOLD_SECONDS
            ))
        );
    }

    #[test]
    fn analysis_accepts_complete_audio_settings() {
        let source_key = acacia_asset::AssetKey::project("assets/music.wav").unwrap();
        let asset_id = source_key.deterministic_id();
        let request = ImportAnalyzeRequest::new(
            asset_id,
            source_key.clone(),
            "/project/assets/music.wav",
            "/project/assets",
            settings("streaming", 4.0),
            acacia_asset::ImportTarget::default(),
            [(source_key, asset_id)].into_iter().collect(),
        )
        .unwrap();
        let analysis = AudioImporter.analyze(&request).expect("analyze audio");
        assert_eq!(analysis.action_variant(), "v1");
    }

    #[test]
    fn import_wav_writes_header() {
        let source_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_file = source_dir.join("sound.wav");
        fs::write(&source_file, generate_wav_bytes(48_000, 2, 256)).expect("write source");

        let asset_id = AssetId::new();
        let ctx = crate::test_support::execute_request(
            asset_id,
            source_file.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            default_settings(),
        );

        let result = AudioImporter.execute(&ctx).expect("import should succeed");

        assert!(result.outputs[0].output_path.ends_with(".acaciadata"));
        let cached = fs::read(&result.outputs[0].output_path).expect("read cached file");
        assert_eq!(&cached[..4], b"AAUD");
        let version = u32::from_le_bytes(cached[4..8].try_into().unwrap());
        assert_eq!(
            version,
            acacia_audio::stream::imported::IMPORTED_AUDIO_VERSION_V1
        );
        let codec = u32::from_le_bytes(cached[8..12].try_into().unwrap());
        assert_eq!(codec, 0);
        let load_type = u32::from_le_bytes(cached[12..16].try_into().unwrap());
        assert_eq!(load_type, 0);
        let sample_rate = u32::from_le_bytes(cached[16..20].try_into().unwrap());
        assert_eq!(sample_rate, 48_000);
        let channels = u32::from_le_bytes(cached[20..24].try_into().unwrap());
        assert_eq!(channels, 2);
        let frames = u64::from_le_bytes(cached[24..32].try_into().unwrap());
        assert_eq!(frames, 256);

        fs::remove_dir_all(&source_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn import_accepts_uppercase_wav_extension() {
        let source_dir = make_temp_dir();
        let cache_dir = make_temp_dir();
        let source_file = source_dir.join("sound.WAV");
        fs::write(&source_file, generate_wav_bytes(44_100, 1, 16)).expect("write source");

        let ctx = crate::test_support::execute_request(
            AssetId::new(),
            source_file.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            default_settings(),
        );
        let result = AudioImporter.execute(&ctx).expect("uppercase WAV imports");

        assert_eq!(result.outputs[0].type_name, "acacia.audio.audioclip");
        fs::remove_dir_all(source_dir).ok();
        fs::remove_dir_all(cache_dir).ok();
    }

    #[test]
    fn import_wav_settings_force_streaming() {
        let source_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_file = source_dir.join("music.wav");
        fs::write(&source_file, generate_wav_bytes(48_000, 2, 256)).expect("write source");
        let asset_id = AssetId::new();
        let ctx = crate::test_support::execute_request(
            asset_id,
            source_file.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            settings("streaming", 2.0),
        );

        let result = AudioImporter.execute(&ctx).expect("import should succeed");

        let cached = fs::read(&result.outputs[0].output_path).expect("read cached file");
        let load_type = u32::from_le_bytes(cached[12..16].try_into().unwrap());
        assert_eq!(load_type, 1);

        fs::remove_dir_all(&source_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn import_ogg_rejects_invalid_payload() {
        let source_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_file = source_dir.join("music.ogg");
        fs::write(&source_file, b"OggS\x00\x02\x00\x00").expect("write source");

        let asset_id = AssetId::new();
        let ctx = crate::test_support::execute_request(
            asset_id,
            source_file.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            default_settings(),
        );

        let result = AudioImporter.execute(&ctx);
        assert!(
            result.is_err(),
            "invalid Ogg should fail metadata inspection"
        );

        fs::remove_dir_all(&source_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn auto_load_type_uses_the_configured_threshold() {
        let source_dir = make_temp_dir();
        let cache_dir = make_temp_dir();
        let source_file = source_dir.join("threshold.wav");
        fs::write(&source_file, generate_wav_bytes(48_000, 1, 256)).expect("write source");

        let ctx = crate::test_support::execute_request(
            AssetId::new(),
            source_file.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            settings("auto", 0.001),
        );
        let result = AudioImporter.execute(&ctx).expect("auto settings import");
        let cached = fs::read(&result.outputs[0].output_path).expect("read cached file");

        assert_eq!(u32::from_le_bytes(cached[12..16].try_into().unwrap()), 1);
        fs::remove_dir_all(source_dir).ok();
        fs::remove_dir_all(cache_dir).ok();
    }

    #[test]
    fn import_rejects_empty_audio() {
        let source_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_file = source_dir.join("empty.wav");
        fs::write(&source_file, b"").expect("write source");

        let asset_id = AssetId::new();
        let ctx = crate::test_support::execute_request(
            asset_id,
            source_file.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            default_settings(),
        );

        let result = AudioImporter.execute(&ctx);
        assert!(result.is_err(), "empty audio should fail");

        fs::remove_dir_all(&source_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }
}
