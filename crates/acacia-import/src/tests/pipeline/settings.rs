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
fn stored_custom_settings_reach_analysis_and_execution_with_defaults() {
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
    let materialized = settings_probe_schema()
        .materialize_optional_defaults(&custom)
        .expect("materialize custom settings");

    let mut pipeline = pipeline_with_importer(&asset_dir, &cache_dir, SettingsProbeImporter);
    pipeline
        .configure_importer_settings(&source_path, custom.clone())
        .unwrap();

    let outcome = pipeline
        .import_file(&source_path)
        .expect("import custom settings");
    let output_path = resolved_output_path(&pipeline, outcome.asset_id);
    let custom_bytes = materialized.canonical_bytes();

    assert_eq!(fs::read(output_path).unwrap(), custom_bytes);
    assert_eq!(
        pipeline
            .registry()
            .lookup(outcome.asset_id)
            .unwrap()
            .importer()
            .unwrap()
            .settings(),
        &materialized
    );

    fs::remove_dir_all(&asset_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn stored_optional_defaults_upgrade_only_through_a_committed_transaction() {
    let asset_dir = make_temp_dir();
    let project_dir = asset_dir.parent().unwrap().to_path_buf();
    let source_path = asset_dir.join("legacy.settingsprobe");
    fs::write(&source_path, b"source").expect("write source");
    let legacy = acacia_asset::ImporterSettings::new([
        (
            "mode",
            acacia_asset::ImporterSettingValue::String("fast".to_owned()),
        ),
        ("quality", acacia_asset::ImporterSettingValue::Integer(25)),
    ])
    .expect("legacy settings");
    let mut seed = acacia_asset::ProjectImportStore::begin_write(&project_dir)
        .expect("begin legacy generation");
    *seed.registry_mut() = acacia_asset::AssetRegistry::from_toml(
        r#"schema = 1

[[assets]]
id = "11111111-2222-4333-8444-555555555555"
path = "assets/legacy.settingsprobe"
key = "project://assets/legacy.settingsprobe"
type_name = "SettingsProbe"

[assets.importer]
importer_id = "test-settings-probe"

[assets.importer.settings]
mode = "fast"
quality = 25
"#,
    )
    .expect("parse legacy registry");
    let asset_id = seed
        .registry()
        .lookup_by_path("assets/legacy.settingsprobe")
        .expect("legacy registry entry")
        .id();
    let legacy_store = seed.commit().expect("commit legacy generation");
    let legacy_generation = legacy_store
        .generation_sha256()
        .expect("legacy generation hash")
        .clone();
    drop(legacy_store);

    {
        let mut pipeline = pipeline_with_importer(&asset_dir, &project_dir, SettingsProbeImporter);
        pipeline.load_state().expect("load legacy settings");
        let materialized = pipeline
            .registry()
            .lookup(asset_id)
            .expect("materialized registry entry")
            .importer()
            .expect("materialized importer binding")
            .settings();
        assert_eq!(
            materialized.get("aliases"),
            Some(&acacia_asset::ImporterSettingValue::Table(
                std::collections::BTreeMap::new()
            ))
        );
    }

    let after_abort =
        acacia_asset::ProjectImportStore::open(&project_dir).expect("open generation after abort");
    assert_eq!(after_abort.generation_sha256(), Some(&legacy_generation));
    assert_eq!(
        after_abort
            .registry()
            .lookup(asset_id)
            .expect("legacy registry entry after abort")
            .importer()
            .expect("legacy importer binding after abort")
            .settings(),
        &legacy
    );
    drop(after_abort);

    let committed_generation = {
        let mut pipeline = pipeline_with_importer(&asset_dir, &project_dir, SettingsProbeImporter);
        pipeline.load_state().expect("reload legacy settings");
        pipeline.save_state().expect("commit materialized settings")
    };
    assert_ne!(committed_generation, legacy_generation);
    let committed =
        acacia_asset::ProjectImportStore::open(&project_dir).expect("open materialized generation");
    let committed_settings = committed
        .registry()
        .lookup(asset_id)
        .expect("materialized registry entry after commit")
        .importer()
        .expect("materialized importer binding after commit")
        .settings();
    assert_eq!(committed_settings.get("mode"), legacy.get("mode"));
    assert_eq!(committed_settings.get("quality"), legacy.get("quality"));
    assert_eq!(
        committed_settings.get("aliases"),
        Some(&acacia_asset::ImporterSettingValue::Table(
            std::collections::BTreeMap::new()
        ))
    );
    drop(committed);

    let stable_generation = {
        let mut pipeline = pipeline_with_importer(&asset_dir, &project_dir, SettingsProbeImporter);
        pipeline.load_state().expect("load materialized settings");
        pipeline
            .save_state()
            .expect("recommit materialized settings")
    };
    assert_eq!(stable_generation, committed_generation);

    fs::remove_dir_all(&project_dir).ok();
}
