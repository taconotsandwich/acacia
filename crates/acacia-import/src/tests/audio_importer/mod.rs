use super::*;
use acacia_audio_codec::stream::imported::{ImportedAudioBytes, parse_imported_audio};
use acacia_core::AssetId;

mod ambisonics;
mod conversion;

const TONE_FLAC: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../acacia-audio-codec/src/tests/stream/fixtures/tone.flac"
));
const TONE_OPUS: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../acacia-audio-codec/src/tests/stream/fixtures/tone.opus"
));
const TONE_QOA: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/tone.qoa"
));
const TONE_VORBIS: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/tone.ogg"
));

fn settings(load_type: &str, streaming_threshold_seconds: f64) -> ImporterSettings {
    ImporterSettings::new([
        (
            "ambisonic_format",
            ImporterSettingValue::String("auto".into()),
        ),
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
    let frames = u32::try_from(frames).expect("test frame count fits u32");
    let block_align = channels * 2;
    let data_len = frames * u32::from(block_align);
    let mut bytes = Vec::with_capacity(44 + data_len as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&channels.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(&(sample_rate * u32::from(block_align)).to_le_bytes());
    bytes.extend_from_slice(&block_align.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    bytes.resize(44 + data_len as usize, 0);
    bytes
}

fn import_audio(
    file_name: &str,
    source_bytes: &[u8],
    importer_settings: ImporterSettings,
) -> ImportedAudioBytes {
    let source_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let source_file = source_dir.join(file_name);
    fs::write(&source_file, source_bytes).expect("write source audio");

    let ctx = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        importer_settings,
    );
    let result = AudioImporter
        .execute(&ctx, &mut ())
        .expect("import audio fixture");
    let cached = fs::read(&result.outputs[0].output_path).expect("read imported audio");
    let imported = parse_imported_audio(&cached)
        .expect("importer writes the native audio magic")
        .expect("importer writes a valid native audio header");

    fs::remove_dir_all(source_dir).ok();
    fs::remove_dir_all(cache_dir).ok();
    imported
}

fn assert_imported_audio(
    imported: &ImportedAudioBytes,
    source_bytes: &[u8],
    codec: AudioCodec,
    sample_rate: u32,
    channels: u16,
    frames: u64,
    duration: f64,
) {
    assert_eq!(imported.codec, codec);
    assert_eq!(imported.load_type, AudioClipLoadType::Streaming);
    assert_eq!(imported.sample_rate, sample_rate);
    assert_eq!(imported.channels, channels);
    assert_eq!(imported.frames, frames);
    assert_eq!(imported.encoded.as_ref(), source_bytes);
    let imported_duration = imported.frames as f64 / f64::from(imported.sample_rate);
    assert!((imported_duration - duration).abs() < f64::EPSILON);
}

#[test]
fn extensions_list_every_supported_audio_format() {
    let importer = AudioImporter;
    let exts = importer.metadata().extensions;
    assert_eq!(
        exts,
        ["wav", "ogg", "flac", "opus", "qoa", "mp3"].map(str::to_string)
    );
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
    assert_eq!(analysis.action_variant(), "2");
}

#[test]
fn import_wav_writes_header() {
    let source_dir = make_temp_dir();
    let cache_dir = make_temp_dir();

    let source_file = source_dir.join("sound.wav");
    fs::write(&source_file, generate_wav_bytes(48_000, 2, 256)).expect("write source");

    let asset_id = AssetId::new();
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        default_settings(),
    );

    let result = AudioImporter
        .execute(&ctx, &mut ())
        .expect("import should succeed");

    assert!(result.outputs[0].output_path.ends_with(".acaciadata"));
    let cached = fs::read(&result.outputs[0].output_path).expect("read cached file");
    assert_eq!(&cached[..4], b"AAUD");
    let version = u32::from_le_bytes(cached[4..8].try_into().unwrap());
    assert_eq!(
        version,
        acacia_audio_codec::stream::imported::IMPORTED_AUDIO_VERSION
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

    let ctx = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        default_settings(),
    );
    let result = AudioImporter
        .execute(&ctx, &mut ())
        .expect("uppercase WAV imports");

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
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        settings("streaming", 2.0),
    );

    let result = AudioImporter
        .execute(&ctx, &mut ())
        .expect("import should succeed");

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
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        default_settings(),
    );

    let result = AudioImporter.execute(&ctx, &mut ());
    assert!(
        result.is_err(),
        "invalid Ogg should fail metadata inspection"
    );

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn imports_flac_opus_and_qoa_fixtures_as_streaming_clips() {
    for (file_name, source_bytes, codec, sample_rate, channels, frames, duration) in [
        (
            "tone.flac",
            TONE_FLAC,
            AudioCodec::Flac,
            44_100,
            2,
            22_050,
            0.5,
        ),
        (
            "tone.opus",
            TONE_OPUS,
            AudioCodec::Opus,
            48_000,
            1,
            48_000,
            1.0,
        ),
        (
            "tone.qoa",
            TONE_QOA,
            AudioCodec::Qoa,
            44_100,
            2,
            22_050,
            0.5,
        ),
    ] {
        let imported = import_audio(file_name, source_bytes, settings("streaming", 2.0));
        assert_imported_audio(
            &imported,
            source_bytes,
            codec,
            sample_rate,
            channels,
            frames,
            duration,
        );
    }
}

#[test]
fn ogg_opus_is_tagged_from_its_payload() {
    let imported = import_audio("tone.ogg", TONE_OPUS, settings("streaming", 2.0));
    assert_imported_audio(
        &imported,
        TONE_OPUS,
        AudioCodec::Opus,
        48_000,
        1,
        48_000,
        1.0,
    );
}

#[test]
fn imports_ogg_vorbis_through_the_probe() {
    let imported = import_audio("tone.ogg", TONE_VORBIS, settings("streaming", 2.0));
    assert_imported_audio(
        &imported,
        TONE_VORBIS,
        AudioCodec::Vorbis,
        32_000,
        2,
        8_000,
        0.25,
    );
}

#[test]
fn import_flac_garbage_returns_an_import_error() {
    let source_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let source_file = source_dir.join("garbage.flac");
    fs::write(&source_file, b"fLaCgarbage").expect("write source");

    let ctx = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        default_settings(),
    );
    let error = AudioImporter
        .execute(&ctx, &mut ())
        .expect_err("garbage FLAC must fail");
    match error {
        AssetRegistryError::Import(message) => {
            assert!(message.contains("failed to inspect audio"));
        }
        other => panic!("expected importer error, got {other}"),
    }

    fs::remove_dir_all(source_dir).ok();
    fs::remove_dir_all(cache_dir).ok();
}

#[test]
fn auto_load_type_uses_the_configured_threshold() {
    let source_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let source_file = source_dir.join("threshold.wav");
    fs::write(&source_file, generate_wav_bytes(48_000, 1, 256)).expect("write source");

    let ctx = acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        settings("auto", 0.001),
    );
    let result = AudioImporter
        .execute(&ctx, &mut ())
        .expect("auto settings import");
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
    let ctx = acacia_import_test_support::requests::execute_request(
        asset_id,
        source_file.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        default_settings(),
    );

    let result = AudioImporter.execute(&ctx, &mut ());
    assert!(result.is_err(), "empty audio should fail");

    fs::remove_dir_all(&source_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn mp3_import_preserves_encoded_bytes_and_gapless_metadata_for_both_load_types() {
    let source = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../acacia-audio-codec/src/tests/stream/fixtures/tone-vbr-id3.mp3"
    ));
    for (setting, load_type) in [
        ("buffer", AudioClipLoadType::Buffer),
        ("streaming", AudioClipLoadType::Streaming),
    ] {
        let imported = import_audio("tone.MP3", source, settings(setting, 2.0));
        assert_eq!(imported.codec, AudioCodec::Mp3);
        assert_eq!(imported.load_type, load_type);
        assert_eq!(imported.sample_rate, 44_100);
        assert_eq!(imported.channels, 2);
        assert_eq!(imported.frames, 22_050);
        assert_eq!(imported.encoded.as_ref(), source);
    }
}

#[test]
fn mp3_extension_rejects_other_codecs_and_truncated_frames() {
    let mp3 = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../acacia-audio-codec/src/tests/stream/fixtures/tone-cbr.mp3"
    ));
    for bytes in [TONE_FLAC, &mp3[..mp3.len() - 1], b"ID3broken"] {
        let source_dir = tempfile::tempdir().unwrap();
        let cache_dir = tempfile::tempdir().unwrap();
        let path = source_dir.path().join("bad.mp3");
        fs::write(&path, bytes).unwrap();
        let ctx = acacia_import_test_support::requests::execute_request(
            AssetId::new(),
            path.to_string_lossy().to_string(),
            cache_dir.path().to_string_lossy().to_string(),
            default_settings(),
        );
        assert!(AudioImporter.execute(&ctx, &mut ()).is_err());
    }
}
