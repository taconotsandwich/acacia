use super::*;

#[test]
fn import_cache_retry_defaults_to_once() {
    let manifest = parse_test_manifest(
        r#"
[engine]
version = "0.1.0"
"#,
    );

    assert_eq!(manifest.assets.import_cache_retry, ImportCacheRetry::Once);
}

#[test]
fn import_cache_retry_parses_once_and_off() {
    for (value, expected) in [("once", ImportCacheRetry::Once), ("off", ImportCacheRetry::Off)] {
        let manifest = parse_test_manifest(&format!("[assets]\nimport_cache_retry = {value:?}\n"));
        assert_eq!(manifest.assets.import_cache_retry, expected, "value {value:?}");
    }
}

#[test]
fn import_cache_retry_rejects_unknown_values() {
    for value in ["\"twice\"", "\"Once\"", "\"on\"", "true", "1"] {
        let result = ProjectManifest::from_toml(&with_engine_packages(&format!(
            "[assets]\nimport_cache_retry = {value}\n"
        )));
        assert!(
            matches!(result, Err(ManifestError::Parse(_))),
            "accepted import_cache_retry = {value}"
        );
    }
}
