use super::*;

#[test]
fn empty_data_directory_records_a_fatal_server_startup_error() {
    let data_dir = tempfile::tempdir().unwrap();
    let mut app = App::new();

    boot_project_from_data_dir(&mut app, data_dir.path());

    let failure = app.world.resource::<StartupFailure>();
    assert!(failure.summary().contains("runtime.bin"));
}

#[test]
fn missing_catalog_records_a_fatal_server_startup_error() {
    let data_dir = tempfile::tempdir().unwrap();
    std::fs::write(
        data_dir.path().join("runtime.bin"),
        encode_minimal_runtime_manifest(),
    )
    .unwrap();
    let mut app = App::new();

    boot_project_from_data_dir(&mut app, data_dir.path());

    let failure = app.world.resource::<StartupFailure>();
    assert!(failure.summary().contains("catalog.bin"));
}

#[test]
fn malformed_runtime_metadata_records_a_fatal_server_startup_error() {
    let data_dir = tempfile::tempdir().unwrap();
    std::fs::write(data_dir.path().join("catalog.bin"), b"").unwrap();
    std::fs::write(
        data_dir.path().join("runtime.bin"),
        b"not a binary manifest",
    )
    .unwrap();
    let mut app = App::new();

    boot_project_from_data_dir(&mut app, data_dir.path());

    let failure = app.world.resource::<StartupFailure>();
    assert_eq!(failure.errors().len(), 1);
    assert!(
        failure
            .summary()
            .contains("failed to load runtime metadata")
    );
}

#[test]
fn malformed_project_settings_record_a_fatal_server_startup_error() {
    let data_dir = tempfile::tempdir().unwrap();
    std::fs::write(
        data_dir.path().join("runtime.bin"),
        encode_minimal_runtime_manifest(),
    )
    .unwrap();
    std::fs::write(
        data_dir.path().join("catalog.bin"),
        acacia_loader::BinaryCatalog::encode(&[], &[]).unwrap(),
    )
    .unwrap();
    let settings_dir = acacia_app::SettingsScope::Project
        .directory(data_dir.path(), None)
        .unwrap();
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(settings_dir.join("physics2d.acaciadata"), "not = [valid").unwrap();
    let mut app = App::new();
    app.add_plugins(acacia_app::ServerPlugins);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);

    boot_project_from_data_dir(&mut app, data_dir.path());

    let failure = app.world.resource::<StartupFailure>();
    assert!(
        failure
            .summary()
            .contains("failed to load project settings")
    );
    assert!(failure.summary().contains("physics2d.acaciadata"));
}
