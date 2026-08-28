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

    let result = AudioImporter
        .execute(&ctx, &mut ())
        .expect("import should succeed");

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
    let ctx = crate::test_support::execute_request(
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
    let ctx = crate::test_support::execute_request(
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
    let ctx = crate::test_support::execute_request(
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
