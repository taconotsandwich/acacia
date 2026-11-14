use super::*;

#[test]
fn missing_runtime_data_directory_is_fatal_for_players() {
    let mut app = App::new();

    let project = load_discovered_project(&mut app, None);

    assert!(project.is_none());
    let failure = app.world.resource::<StartupFailure>();
    assert_eq!(failure.summary(), "runtime data directory not found");
}

#[test]
fn missing_runtime_metadata_is_fatal_for_players() {
    let data_dir = tempfile::tempdir().unwrap();
    std::fs::write(data_dir.path().join("catalog.bin"), b"").unwrap();
    let mut app = App::new();

    let project = load_project_from_data_dir(&mut app, data_dir.path().to_path_buf());

    assert!(project.is_none());
    let failure = app.world.resource::<StartupFailure>();
    assert!(failure.summary().contains("required file"));
    assert!(failure.summary().contains("runtime.bin"));
}

#[test]
fn runtime_config_loader_rejects_missing_manifest() {
    let data_dir = tempfile::tempdir().unwrap();

    assert!(RuntimeConfig::load(data_dir.path()).is_err());
}

#[test]
fn runtime_config_without_startup_world_remains_valid() {
    let data_dir = tempfile::tempdir().unwrap();
    let mut app = App::new();

    let result = load_startup_node(&mut app, data_dir.path(), &RuntimeConfig::default());

    assert!(result.is_ok());
    assert!(app.world.get_resource::<StartupFailure>().is_none());
}

#[cfg(all(
    feature = "native-plugin-dylib",
    not(feature = "native-plugin-embedded")
))]
#[test]
fn dylib_product_rejects_embedded_plugin_metadata() {
    let config = RuntimeConfig {
        embedded_native_plugins: vec!["gameplay".to_string()],
        ..RuntimeConfig::default()
    };

    assert_eq!(
        validate_native_plugin_product(&config),
        Err("dylib runtime product cannot boot embedded native plugin metadata".to_string())
    );
}

#[cfg(feature = "native-plugin-embedded")]
#[test]
fn embedded_product_requires_linked_plugins() {
    assert_eq!(
        validate_native_plugin_product(&RuntimeConfig::default()),
        Err("embedded runtime product requires at least one native plugin, found 0".to_string())
    );

    let valid = RuntimeConfig {
        embedded_native_plugins: vec!["gameplay".to_string()],
        ..RuntimeConfig::default()
    };
    assert_eq!(validate_native_plugin_product(&valid), Ok(()));

    let multiple = RuntimeConfig {
        embedded_native_plugins: vec!["gameplay".to_string(), "tools".to_string()],
        ..RuntimeConfig::default()
    };
    assert_eq!(validate_native_plugin_product(&multiple), Ok(()));
}

#[cfg(all(
    feature = "native-plugin-embedded",
    not(feature = "native-plugin-dylib")
))]
#[test]
fn embedded_product_rejects_dylib_plugin_metadata() {
    let mut native_plugins = std::collections::HashMap::new();
    native_plugins.insert(
        "gameplay".to_string(),
        "plugins/libgameplay.dylib".to_string(),
    );
    let config = RuntimeConfig {
        native_plugins,
        embedded_native_plugins: vec!["gameplay".to_string()],
        ..RuntimeConfig::default()
    };

    assert_eq!(
        validate_native_plugin_product(&config),
        Err("embedded runtime product cannot boot native plugin dylib metadata".to_string())
    );
}

#[cfg(all(feature = "native-plugin-dylib", feature = "native-plugin-embedded"))]
#[test]
fn a_product_with_both_features_boots_linked_plugins_and_libraries() {
    let mut native_plugins = std::collections::HashMap::new();
    native_plugins.insert(
        "fastnoise".to_string(),
        "plugins/libfastnoise.dylib".to_string(),
    );
    let config = RuntimeConfig {
        native_plugins,
        embedded_native_plugins: vec!["gameplay".to_string()],
        ..RuntimeConfig::default()
    };

    assert_eq!(validate_native_plugin_product(&config), Ok(()));
    assert_eq!(
        validate_native_plugin_product(&RuntimeConfig {
            embedded_native_plugins: Vec::new(),
            ..config
        }),
        Err("embedded runtime product requires at least one native plugin, found 0".to_string())
    );
}

#[cfg(not(any(feature = "native-plugin-dylib", feature = "native-plugin-embedded")))]
#[test]
fn pluginless_product_rejects_all_native_plugin_metadata() {
    let config = RuntimeConfig {
        embedded_native_plugins: vec!["gameplay".to_string()],
        ..RuntimeConfig::default()
    };

    assert_eq!(
        validate_native_plugin_product(&config),
        Err("runtime product was built without native plugin support".to_string())
    );
    assert_eq!(
        validate_native_plugin_product(&RuntimeConfig::default()),
        Ok(())
    );
}

#[test]
fn malformed_runtime_metadata_is_fatal_for_players() {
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
    assert!(
        failure
            .summary()
            .contains("failed to load runtime metadata")
    );
}

#[test]
fn malformed_project_settings_are_fatal_for_players() {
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
    std::fs::write(
        settings_dir.join("unknown.acaciadata"),
        b"not a baked value",
    )
    .unwrap();
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);

    boot_project_from_data_dir(&mut app, data_dir.path());

    let failure = app.world.resource::<StartupFailure>();
    assert!(
        failure
            .summary()
            .contains("failed to load project settings")
    );
    assert!(failure.summary().contains("unknown.acaciadata"));
}

#[test]
fn gamma_color_space_is_only_for_compositions_that_draw_nothing_but_ui() {
    let composition = |packages: &[&str]| RuntimeConfig {
        engine_packages: packages.iter().map(|package| package.to_string()).collect(),
        ..RuntimeConfig::default()
    };
    let mut app = App::new();
    app.world.insert_resource(acacia_app::PlayerConfig {
        color_space: acacia_app::ColorSpace::Gamma,
        ..Default::default()
    });

    assert_eq!(
        validate_color_space(&app, &composition(&["acacia-ui", "acacia-window"])),
        Ok(())
    );
    for package in ["acacia-rendering2d", "acacia-rendering3d", "acacia-post"] {
        let error = validate_color_space(&app, &composition(&["acacia-ui", package])).unwrap_err();
        assert!(error.contains(package), "{error}");
    }

    app.world
        .insert_resource(acacia_app::PlayerConfig::default());
    assert_eq!(
        validate_color_space(&app, &composition(&["acacia-rendering3d"])),
        Ok(())
    );
}
