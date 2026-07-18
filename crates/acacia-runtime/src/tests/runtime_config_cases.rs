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
