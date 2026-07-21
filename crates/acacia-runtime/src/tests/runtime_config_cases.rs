use super::*;

#[cfg(feature = "acacia-storage")]
#[test]
fn persistence_protection_defaults_to_disabled() {
    let config = RuntimeConfig::default();
    let protection = persistence_protection_from_config(&config).unwrap();
    assert!(protection.is_none());
}

#[cfg(feature = "acacia-storage")]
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

#[cfg(feature = "acacia-storage")]
#[test]
fn persistence_protection_accepts_env_secret() {
    std::env::set_var("ACACIA_TEST_PRESENT_SAVE_KEY", "test-secret");
    let config = RuntimeConfig {
        persistence_encryption: "aes-256-gcm".to_string(),
        persistence_integrity: "hmac-sha256".to_string(),
        persistence_secret_key_env: Some("ACACIA_TEST_PRESENT_SAVE_KEY".to_string()),
        ..RuntimeConfig::default()
    };

    let protection = persistence_protection_from_config(&config).unwrap();
    assert!(protection.is_some());
    std::env::remove_var("ACACIA_TEST_PRESENT_SAVE_KEY");
}

#[cfg(feature = "acacia-storage")]
#[test]
fn persistence_protection_rejects_noncanonical_tokens() {
    let config = RuntimeConfig {
        persistence_encryption: "aes_256_gcm".to_string(),
        ..RuntimeConfig::default()
    };
    assert!(persistence_protection_from_config(&config).is_err());
}

#[test]
fn native_plugins_table_parses_into_map() {
    let toml = "[native_plugins]\nfoo = \"plugins/libfoo.dylib\"\n";
    let config: RuntimeConfig = toml::from_str(toml).expect("config should parse");
    assert_eq!(
        config.native_plugins.get("foo").map(String::as_str),
        Some("plugins/libfoo.dylib")
    );
}

#[test]
fn runtime_config_rejects_startup_scene() {
    let toml = "startup_scene = \"worlds/main.bin\"\n";
    let result = toml::from_str::<RuntimeConfig>(toml);
    assert!(result.is_err());
}
#[cfg(not(target_arch = "wasm32"))]
fn minimal_binary_manifest() -> acacia_loader::RuntimeManifest {
    acacia_loader::RuntimeManifest {
        project_name: String::new(),
        startup_world: None,
        startup_node_bin: None,
        engine_packages: Vec::new(),
        project_settings: Vec::new(),
        graphics: acacia_loader::GraphicsManifest {
            backend: "wgpu".to_string(),
            device_preference: acacia_loader::GraphicsPreference::Auto,
            software_adapter: acacia_loader::SoftwareAdapterPolicy::Forbid,
            adapter_index: None,
        },
        isometric_angle: None,
        y_sort_scale: None,
        max_save_slots: 10,
        persistence_encryption: "none".to_string(),
        persistence_integrity: "none".to_string(),
        persistence_secret_key_env: None,
        static_native_plugins: Vec::new(),
        native_plugins: Vec::new(),
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn runtime_config_load_maps_binary_manifest_fields() {
    let data_dir = tempfile::tempdir().expect("temporary data directory");
    let mut manifest = minimal_binary_manifest();
    manifest.project_name = "Mapped".to_string();
    manifest.engine_packages = vec!["acacia-core".to_string()];
    manifest.graphics.device_preference = acacia_loader::GraphicsPreference::Efficiency;
    manifest.graphics.software_adapter = acacia_loader::SoftwareAdapterPolicy::AllowFallback;
    manifest.isometric_angle = Some(30.0);
    manifest.static_native_plugins = vec!["physics".to_string()];
    manifest.native_plugins = vec![("audio".to_string(), "plugins/audio.dylib".to_string())];
    std::fs::write(
        data_dir.path().join("runtime.bin"),
        acacia_loader::binary_manifest::encode(&manifest),
    )
    .expect("write runtime metadata");

    let config = RuntimeConfig::load(data_dir.path()).expect("manifest should load");
    assert_eq!(config.project_name, "Mapped");
    assert_eq!(config.graphics.device_preference, "efficiency");
    assert_eq!(config.graphics.software_adapter, "allow_fallback");
    assert_eq!(config.isometric_angle, Some(30.0));
    assert_eq!(config.static_native_plugins, vec!["physics".to_string()]);
    assert_eq!(
        config.native_plugins.get("audio").map(String::as_str),
        Some("plugins/audio.dylib")
    );
}
