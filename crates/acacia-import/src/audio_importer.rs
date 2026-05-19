use std::fs;
use std::io::Cursor;
use std::path::Path;

use acacia_asset::{hash_file, AssetRegistryError, ImportContext, ImportResult, Importer};
use acacia_audio::stream::imported::write_imported_audio_header;
use acacia_audio::{AudioClipLoadType, AudioCodec};
use serde::Deserialize;

const DEFAULT_STREAMING_THRESHOLD_SECONDS: f64 = 2.0;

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

#[derive(Debug, Default, Deserialize)]
struct AudioImportSettings {
    #[serde(default)]
    load_type: Option<AudioImportLoadType>,
    #[serde(default)]
    streaming_threshold_seconds: Option<f64>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum AudioImportLoadType {
    Buffer,
    Streaming,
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
    fn extensions(&self) -> &[&str] {
        &["wav", "ogg"]
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(&ctx.source_path);
        let ext = source.extension().and_then(|e| e.to_str()).unwrap_or("");

        let format = match ext {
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
        let settings = read_audio_import_settings(source)?;
        let threshold = settings
            .streaming_threshold_seconds
            .unwrap_or(DEFAULT_STREAMING_THRESHOLD_SECONDS);
        let load_type = settings.load_type.map_or_else(
            || {
                if metadata
                    .duration_seconds()
                    .is_some_and(|duration| duration > threshold)
                {
                    AudioClipLoadType::Streaming
                } else {
                    AudioClipLoadType::Buffer
                }
            },
            |load_type| match load_type {
                AudioImportLoadType::Buffer => AudioClipLoadType::Buffer,
                AudioImportLoadType::Streaming => AudioClipLoadType::Streaming,
            },
        );

        // Write engine-native audio format into the normal imported .bin cache:
        //   [4] magic "AAUD"
        //   [4] version (u32 LE)
        //   [4] codec id (u32 LE)
        //   [4] load type (u32 LE)
        //   [4] sample rate (u32 LE)
        //   [4] channel count (u32 LE)
        //   [8] frame count (u64 LE)
        //   [4] data length (u32 LE)
        //   [N] original encoded audio data
        let output_filename = format!("{}.bin", ctx.asset_id);
        let output_path = Path::new(&ctx.cache_dir).join(&output_filename);
        fs::create_dir_all(&ctx.cache_dir)?;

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
        let output_hash = hash_file(&output_path)?;

        Ok(ImportResult::single(
            ctx.asset_id,
            "AudioClip",
            output_path.to_string_lossy().to_string(),
            output_hash,
            std::mem::take(&mut ctx.dependencies),
        ))
    }
}

fn read_audio_import_settings(source: &Path) -> Result<AudioImportSettings, AssetRegistryError> {
    let Some(file_name) = source.file_name().and_then(|name| name.to_str()) else {
        return Ok(AudioImportSettings::default());
    };
    let sidecar = source.with_file_name(format!("{file_name}.audioimport"));
    if !sidecar.exists() {
        return Ok(AudioImportSettings::default());
    }
    let source = fs::read_to_string(&sidecar)?;
    toml::from_str(&source).map_err(|err| {
        AssetRegistryError::Import(format!(
            "failed to parse audio import settings '{}': {err}",
            sidecar.display()
        ))
    })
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
        let exts = importer.extensions();
        assert!(exts.contains(&"wav"));
        assert!(exts.contains(&"ogg"));
    }

    #[test]
    fn import_wav_writes_header() {
        let source_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_file = source_dir.join("sound.wav");
        fs::write(&source_file, generate_wav_bytes(48_000, 2, 256)).expect("write source");

        let asset_id = AssetId::new();
        let mut ctx = ImportContext {
            asset_id,
            source_path: source_file.to_string_lossy().to_string(),
            cache_dir: cache_dir.to_string_lossy().to_string(),
            dependencies: Vec::new(),
            asset_dir: None,
            source_relative_path: None,
            asset_ids_by_path: std::collections::HashMap::new(),
        };

        let result = AudioImporter
            .import(&mut ctx)
            .expect("import should succeed");

        assert!(result.output_path.ends_with(".bin"));

        let cached = fs::read(&result.output_path).expect("read cached file");
        assert_eq!(&cached[..4], b"AAUD");
        let version = u32::from_le_bytes(cached[4..8].try_into().unwrap());
        assert_eq!(version, 2);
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
    fn import_wav_sidecar_forces_streaming() {
        let source_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_file = source_dir.join("music.wav");
        fs::write(&source_file, generate_wav_bytes(48_000, 2, 256)).expect("write source");
        fs::write(
            source_dir.join("music.wav.audioimport"),
            "load_type = \"streaming\"\n",
        )
        .expect("write sidecar");

        let asset_id = AssetId::new();
        let mut ctx = ImportContext {
            asset_id,
            source_path: source_file.to_string_lossy().to_string(),
            cache_dir: cache_dir.to_string_lossy().to_string(),
            dependencies: Vec::new(),
            asset_dir: None,
            source_relative_path: None,
            asset_ids_by_path: std::collections::HashMap::new(),
        };

        let result = AudioImporter
            .import(&mut ctx)
            .expect("import should succeed");

        let cached = fs::read(&result.output_path).expect("read cached file");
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
        let mut ctx = ImportContext {
            asset_id,
            source_path: source_file.to_string_lossy().to_string(),
            cache_dir: cache_dir.to_string_lossy().to_string(),
            dependencies: Vec::new(),
            asset_dir: None,
            source_relative_path: None,
            asset_ids_by_path: std::collections::HashMap::new(),
        };

        let result = AudioImporter.import(&mut ctx);
        assert!(
            result.is_err(),
            "invalid Ogg should fail metadata inspection"
        );

        fs::remove_dir_all(&source_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }

    #[test]
    fn import_rejects_empty_audio() {
        let source_dir = make_temp_dir();
        let cache_dir = make_temp_dir();

        let source_file = source_dir.join("empty.wav");
        fs::write(&source_file, b"").expect("write source");

        let asset_id = AssetId::new();
        let mut ctx = ImportContext {
            asset_id,
            source_path: source_file.to_string_lossy().to_string(),
            cache_dir: cache_dir.to_string_lossy().to_string(),
            dependencies: Vec::new(),
            asset_dir: None,
            source_relative_path: None,
            asset_ids_by_path: std::collections::HashMap::new(),
        };

        let result = AudioImporter.import(&mut ctx);
        assert!(result.is_err(), "empty audio should fail");

        fs::remove_dir_all(&source_dir).ok();
        fs::remove_dir_all(&cache_dir).ok();
    }
}
