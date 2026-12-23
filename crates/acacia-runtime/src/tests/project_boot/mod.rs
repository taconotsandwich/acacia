use super::*;

#[test]
fn empty_data_directory_records_a_fatal_server_startup_error() {
    let data_dir = tempfile::tempdir().unwrap();
    let mut app = App::new();

    boot_project_from_data_dir(&mut app, data_dir.path());

    let failure = app.world.resource::<StartupError>();
    assert!(failure.summary().contains("runtime.bin"));
}

#[test]
fn missing_catalog_records_a_fatal_server_startup_error() {
    let data_dir = tempfile::tempdir().unwrap();
    std::fs::write(data_dir.path().join("runtime.bin"), encode_minimal_runtime_manifest()).unwrap();
    let mut app = App::new();

    boot_project_from_data_dir(&mut app, data_dir.path());

    let failure = app.world.resource::<StartupError>();
    assert!(failure.summary().contains("catalog.bin"));
}

#[test]
fn malformed_runtime_metadata_records_a_fatal_server_startup_error() {
    let data_dir = tempfile::tempdir().unwrap();
    std::fs::write(data_dir.path().join("catalog.bin"), b"").unwrap();
    std::fs::write(data_dir.path().join("runtime.bin"), b"not a binary manifest").unwrap();
    let mut app = App::new();

    boot_project_from_data_dir(&mut app, data_dir.path());

    let failure = app.world.resource::<StartupError>();
    assert_eq!(failure.errors().len(), 1);
    assert!(failure.summary().contains("failed to load runtime metadata"));
}

#[test]
fn malformed_project_settings_record_a_fatal_server_startup_error() {
    let data_dir = tempfile::tempdir().unwrap();
    std::fs::write(data_dir.path().join("runtime.bin"), encode_minimal_runtime_manifest()).unwrap();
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

    let failure = app.world.resource::<StartupError>();
    assert!(failure.summary().contains("failed to load project settings"));
    assert!(failure.summary().contains("physics2d.acaciadata"));
}

/// The window is described once the project's own settings are in, so a game
/// whose window never opens reads them too.
#[cfg(all(feature = "internal-window", not(feature = "native-plugin-embedded")))]
#[test]
fn a_booted_project_describes_the_games_window_from_its_own_settings() {
    let data_dir = tempfile::tempdir().unwrap();
    std::fs::write(data_dir.path().join("runtime.bin"), encode_minimal_runtime_manifest()).unwrap();
    std::fs::write(
        data_dir.path().join("catalog.bin"),
        acacia_loader::BinaryCatalog::encode(&[], &[]).unwrap(),
    )
    .unwrap();
    let settings_dir = acacia_app::SettingsScope::Player
        .directory(data_dir.path(), None)
        .unwrap();
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(
        settings_dir.join("player.acaciadata"),
        "default_width = 1280\ndefault_height = 720\nfullscreen_mode = \"borderless\"\npresent_mode = \"mailbox\"\n",
    )
    .unwrap();
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(acacia_winit::WinitPlugin);

    boot_project_from_data_dir(&mut app, data_dir.path());

    let state = app.world.resource::<acacia_window::WindowState>();
    assert_eq!((state.width, state.height), (1280, 720));
    assert_eq!(state.fullscreen, acacia_app::WindowMode::Borderless);
    assert_eq!(state.present_mode, acacia_app::PresentMode::Mailbox);
}
