use super::*;

#[test]
fn action_cache_defaults_to_disabled() {
    let manifest = parse_test_manifest(
        r#"
[engine]
version = "0.1.0"
"#,
    );

    assert_eq!(manifest.assets.action_cache, None);
}

#[test]
fn action_cache_parses_endpoint_and_optional_bearer_token_environment() {
    let authenticated = parse_test_manifest(
        r#"
[engine]
version = "0.1.0"

[assets.action_cache]
endpoint = "https://cache.example.invalid/acacia"
bearer_token_env = "ACACIA_ACTION_CACHE_TOKEN"
"#,
    );
    assert_eq!(
        authenticated.assets.action_cache,
        Some(ActionCacheConfig {
            endpoint: "https://cache.example.invalid/acacia".to_string(),
            bearer_token_env: Some("ACACIA_ACTION_CACHE_TOKEN".to_string()),
        })
    );

    let anonymous = parse_test_manifest(
        r#"
[engine]
version = "0.1.0"

[assets.action_cache]
endpoint = "https://cache.example.invalid/public"
"#,
    );
    assert_eq!(
        anonymous.assets.action_cache,
        Some(ActionCacheConfig {
            endpoint: "https://cache.example.invalid/public".to_string(),
            bearer_token_env: None,
        })
    );
}

#[test]
fn action_cache_rejects_unknown_fields() {
    let result = ProjectManifest::from_toml(&with_engine_packages(
        r#"
[assets.action_cache]
endpoint = "https://cache.example.invalid/acacia"
token = "inline-secrets-are-not-a-manifest-field"
"#,
    ));

    assert!(matches!(result, Err(ManifestError::Parse(_))));
}
