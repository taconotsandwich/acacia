use super::*;

#[cfg(feature = "acacia-persistence")]
#[test]
fn persistence_protection_defaults_to_disabled() {
    let config = RuntimeConfig::default();
    let protection = persistence_protection_from_config(&config).unwrap();
    assert!(protection.is_none());
}

#[cfg(feature = "acacia-persistence")]
#[test]
fn persistence_protection_requires_configured_secret() {
    let config = RuntimeConfig {
        persistence_encryption: "aes-256-gcm".to_string(),
        persistence_integrity: "hmac-sha256".to_string(),
        persistence_secret_key_env: Some("ACACIA_TEST_MISSING_SAVE_KEY".to_string()),
        ..RuntimeConfig::default()
    };

    let err = persistence_protection_from_config(&config).unwrap_err();
    assert!(err.to_string().contains("is not set"));
}

#[cfg(feature = "acacia-persistence")]
#[test]
fn persistence_protection_accepts_env_secret() {
    // Cargo sets CARGO_PKG_NAME for every test process, so its value is the
    // secret and the test leaves the environment alone.
    let config = RuntimeConfig {
        persistence_encryption: "aes-256-gcm".to_string(),
        persistence_integrity: "hmac-sha256".to_string(),
        persistence_secret_key_env: Some("CARGO_PKG_NAME".to_string()),
        ..RuntimeConfig::default()
    };

    let protection = persistence_protection_from_config(&config).unwrap();
    assert!(protection.is_some());
}

#[cfg(feature = "acacia-persistence")]
#[test]
fn persistence_protection_rejects_noncanonical_tokens() {
    let config = RuntimeConfig {
        persistence_encryption: "aes_256_gcm".to_string(),
        ..RuntimeConfig::default()
    };
    assert!(persistence_protection_from_config(&config).is_err());
}

#[cfg(not(target_arch = "wasm32"))]
fn minimal_binary_manifest() -> acacia_loader::RuntimeManifest {
    acacia_loader::RuntimeManifest {
        engine_identity: acacia_engine_identity::compiled(),
        project_name: String::new(),
        save_name: String::new(),
        startup_world: None,
        startup_node_bin: None,
        engine_packages: Vec::new(),
        project_settings: Vec::new(),
        graphics: acacia_loader::GraphicsManifest {
            device_preference: acacia_core::DevicePreference::Auto,
            software_adapter: acacia_core::SoftwareAdapterPolicy::Forbid,
        },
        max_save_slots: 10,
        persistence_encryption: "none".to_string(),
        persistence_integrity: "none".to_string(),
        persistence_secret_key_env: None,
        embedded_native_plugins: Vec::new(),
        native_plugins: Vec::new(),
        launch: Vec::new(),
        renderers: acacia_loader::RendererManifest::default(),
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn runtime_config_load_maps_binary_manifest_fields() {
    let data_dir = tempfile::tempdir().expect("temporary data directory");
    let mut manifest = minimal_binary_manifest();
    manifest.engine_identity = EngineBuildIdentity::new("0.7.0".into(), "b".repeat(40), true).unwrap();
    manifest.project_name = "Mapped".to_string();
    manifest.engine_packages = vec!["acacia-core".to_string()];
    manifest.graphics.device_preference = acacia_core::DevicePreference::Efficiency;
    manifest.graphics.software_adapter = acacia_core::SoftwareAdapterPolicy::Require;
    manifest.embedded_native_plugins = vec!["physics".to_string()];
    manifest.native_plugins = vec![("audio".to_string(), "plugins/audio.dylib".to_string())];
    manifest.launch = vec![("net.listen".to_string(), " quic://0.0.0.0:7777".to_string())];
    let renderer = acacia_core::AssetId::from_stable_name("mapped-renderer");
    manifest.renderers = acacia_loader::RendererManifest {
        renderers: vec![acacia_loader::BakedRenderer {
            id: renderer,
            pipeline: vec![1, 2, 3],
        }],
        defaults: vec![renderer],
        quality_levels: Vec::new(),
    };
    std::fs::write(
        data_dir.path().join("runtime.bin"),
        acacia_loader::binary_manifest::encode(&manifest).unwrap(),
    )
    .expect("write runtime metadata");

    let config = RuntimeConfig::load(data_dir.path()).expect("manifest should load");
    assert_eq!(config.engine_identity, manifest.engine_identity);
    assert_eq!(config.project_name, "Mapped");
    assert_eq!(
        config.graphics.device_preference,
        acacia_core::DevicePreference::Efficiency
    );
    assert_eq!(
        config.graphics.software_adapter,
        acacia_core::SoftwareAdapterPolicy::Require
    );
    assert_eq!(config.embedded_native_plugins, vec!["physics".to_string()]);
    assert_eq!(
        config.native_plugins.get("audio").map(String::as_str),
        Some("plugins/audio.dylib")
    );
    assert_eq!(
        config.launch,
        [(
            acacia_app::engine::LaunchKey::new("net.listen").unwrap(),
            " quic://0.0.0.0:7777".to_string()
        )]
    );
    assert_eq!(config.renderers, manifest.renderers);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_packed_launch_key_that_is_none_is_refused_by_name() {
    let mut manifest = minimal_binary_manifest();
    manifest.launch = [("net.listen", "a"), ("port", "s3cret-value")]
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .to_vec();

    let error = RuntimeConfig::from_manifest(manifest).unwrap_err();

    let acacia_loader::AssetError::Deserialize(message) = error else {
        panic!("{error:?}");
    };
    assert_eq!(
        message,
        "binary manifest: launch key \"port\" is not valid: a key is two or more segments joined by `.`, each one or \
         more ASCII lowercase letters or digits, such as `net.listen`"
    );
}

#[test]
fn has_rendering_detects_single_render_package() {
    let config = runtime_config_with_packages(&["acacia-rendering3d"]);
    assert!(config.has_rendering());
}

#[test]
fn runtime_config_default_sets_ten_save_slots() {
    let config = RuntimeConfig::default();
    assert_eq!(config.max_save_slots, 10);
}

#[cfg(all(not(target_arch = "wasm32"), feature = "acacia-persistence"))]
#[test]
fn runtime_config_save_name_controls_packed_player_saves_and_browser_prefix() {
    let data_dir = tempfile::tempdir().expect("temporary data directory");
    let mut first = minimal_binary_manifest();
    first.project_name = "alpha-game".to_string();
    first.save_name = "alpha-game".to_string();
    std::fs::write(
        data_dir.path().join("runtime.bin"),
        acacia_loader::binary_manifest::encode(&first).unwrap(),
    )
    .expect("write initial runtime.bin");

    let config_before = RuntimeConfig::load(data_dir.path()).expect("load initial runtime.bin");
    assert_eq!(config_before.project_name, "alpha-game");
    assert_eq!(config_before.save_name, "alpha-game");
    assert_eq!(crate::persistence::app_name(&config_before), "alpha-game");
    assert_eq!(
        acacia_storage::browser_storage_prefix(crate::persistence::app_name(&config_before)),
        "acacia:alpha-game:"
    );

    let save_root = tempfile::tempdir().expect("save root");
    let save_dir = |cfg: &RuntimeConfig| save_root.path().join(crate::persistence::app_name(cfg));

    let saves_before =
        acacia_storage::SaveSystem::new(acacia_storage::FilesystemBackend::new(save_dir(&config_before)), 10);
    let payload = acacia_core::SavePayload::new(b"packed-checkpoint".to_vec(), 1, None).unwrap();
    saves_before.write_raw("slot0", payload).unwrap();

    // Repack after renaming project_name -> "beta-game" while keeping save_name = "alpha-game".
    let mut renamed = first.clone();
    renamed.project_name = "beta-game".to_string();
    std::fs::write(
        data_dir.path().join("runtime.bin"),
        acacia_loader::binary_manifest::encode(&renamed).unwrap(),
    )
    .expect("write renamed runtime.bin");

    let config_after = RuntimeConfig::load(data_dir.path()).expect("load renamed runtime.bin");
    assert_eq!(config_after.project_name, "beta-game");
    assert_eq!(config_after.save_name, "alpha-game");
    assert_eq!(crate::persistence::app_name(&config_after), "alpha-game");
    assert_eq!(
        acacia_storage::browser_storage_prefix(crate::persistence::app_name(&config_after)),
        "acacia:alpha-game:"
    );

    let saves_after =
        acacia_storage::SaveSystem::new(acacia_storage::FilesystemBackend::new(save_dir(&config_after)), 10);
    let loaded = saves_after
        .read_raw("slot0")
        .unwrap()
        .expect("save must survive packed project rename");
    assert_eq!(loaded.data, b"packed-checkpoint");

    // A different save_name must not see alpha-game's saves.
    let mut other = renamed;
    other.save_name = "gamma-game".to_string();
    let config_other = RuntimeConfig::from_manifest(other).unwrap();
    assert_eq!(crate::persistence::app_name(&config_other), "gamma-game");
    assert_eq!(
        acacia_storage::browser_storage_prefix(crate::persistence::app_name(&config_other)),
        "acacia:gamma-game:"
    );
    let saves_other =
        acacia_storage::SaveSystem::new(acacia_storage::FilesystemBackend::new(save_dir(&config_other)), 10);
    assert!(saves_other.read_raw("slot0").unwrap().is_none());
}
