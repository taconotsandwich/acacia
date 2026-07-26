fn settings_probe_schema() -> acacia_asset::ImporterSettingsSchema {
    crate::worker::test_importers::settings_probe_schema()
}

#[test]
fn complete_importer_settings_reach_analysis_and_execution() {
    let asset_dir = make_temp_dir();
    let cache_dir = asset_dir.parent().unwrap().to_path_buf();
    let source_path = asset_dir.join("asset.settingsprobe");
    fs::write(&source_path, b"source").expect("write source");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, SettingsProbeImporter);
    let outcome = pipeline
        .import_file(&source_path)
        .expect("import with complete settings");
    let output_path = resolved_output_path(&pipeline, outcome.asset_id);

    assert_eq!(
        fs::read(output_path).expect("read settings probe output"),
        settings_probe_schema().defaults().canonical_bytes()
    );
    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn stored_custom_settings_reach_analysis_and_execution_unchanged() {
    let asset_dir = make_temp_dir();
    let cache_dir = asset_dir.parent().unwrap().to_path_buf();
    let source_path = asset_dir.join("custom.settingsprobe");
    fs::write(&source_path, b"source").expect("write source");
    let custom = acacia_asset::ImporterSettings::new([
        (
            "mode",
            acacia_asset::ImporterSettingValue::String("fast".to_owned()),
        ),
        ("quality", acacia_asset::ImporterSettingValue::Integer(25)),
    ])
    .unwrap();
    settings_probe_schema().validate(&custom).unwrap();

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, SettingsProbeImporter);
    pipeline
        .configure_importer_settings(&source_path, custom.clone())
        .unwrap();

    let outcome = pipeline
        .import_file(&source_path)
        .expect("import custom settings");
    let output_path = resolved_output_path(&pipeline, outcome.asset_id);
    let custom_bytes = custom.canonical_bytes();

    assert_eq!(fs::read(output_path).unwrap(), custom_bytes);
    assert_eq!(
        pipeline
            .registry()
            .lookup(outcome.asset_id)
            .unwrap()
            .importer()
            .unwrap()
            .settings(),
        &custom
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
