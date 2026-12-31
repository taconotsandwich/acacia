use super::*;
use acacia_audio_core::channels::AudioAmbisonicFormat;

fn configured(format: &str, load_type: &str) -> ImporterSettings {
    let mut values = settings(load_type, 2.0).values().clone();
    values.insert("ambisonic_format".into(), acacia_binary::Value::String(format.into()));
    ImporterSettings::new(values).unwrap()
}

#[test]
fn soundfield_suffixes_and_explicit_settings_survive_both_import_modes() {
    let wav = generate_wav_bytes(48_000, 4, 128);
    for load_type in ["buffer", "streaming"] {
        for (filename, setting, expected) in [
            ("room_ambix.wav", "auto", Some(AudioAmbisonicFormat::Ambix)),
            ("room_FuMa.WAV", "auto", Some(AudioAmbisonicFormat::Fuma)),
            ("room.wav", "fuma", Some(AudioAmbisonicFormat::Fuma)),
            ("room_fuma.wav", "ambix", Some(AudioAmbisonicFormat::Ambix)),
            ("room_ambix.wav", "none", None),
            ("quad.wav", "auto", None),
        ] {
            let imported = import_audio(filename, &wav, configured(setting, load_type));
            assert_eq!(imported.ambisonic_format, expected);
            assert_eq!(&*imported.encoded, wav);
        }
    }
}

#[test]
fn soundfield_import_rejects_stereo_payload_before_writing_an_output() {
    for setting in ["auto", "ambix", "fuma"] {
        let source_dir = make_temp_dir();
        let cache_dir = make_temp_dir();
        let source = source_dir.join("room_ambix.wav");
        fs::write(&source, generate_wav_bytes(48_000, 2, 32)).unwrap();
        let asset_id = AssetId::new();
        let ctx = acacia_import_test_support::requests::execute_request(
            asset_id,
            source.to_string_lossy(),
            cache_dir.to_string_lossy(),
            configured(setting, "buffer"),
        );
        let error = AudioImporter.execute(&ctx, &mut ()).unwrap_err();
        assert!(error.to_string().contains("four channels"));
        assert!(!Path::new(&ctx.output_path(asset_id)).exists());
        fs::remove_dir_all(source_dir).unwrap();
        fs::remove_dir_all(cache_dir).unwrap();
    }
}
