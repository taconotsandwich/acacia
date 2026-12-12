use super::*;

#[test]
fn index_path_sharding() {
    let reg = PackageRegistry::with_path("https://example.com/registry", PathBuf::from("/tmp/test-registry"));
    let path = reg.index_path("pixel-fx");
    assert!(path.ends_with("index/pi/pixel-fx"));
}

#[test]
fn index_path_short_name() {
    let reg = PackageRegistry::with_path("https://example.com/registry", PathBuf::from("/tmp/test-registry"));
    let path = reg.index_path("a");
    assert!(path.ends_with("index/a/a"));
}

#[test]
fn lookup_missing_file() {
    let dir = tempfile::tempdir().unwrap();
    let reg = PackageRegistry::with_path("https://example.com", dir.path().to_path_buf());
    let entries = reg.lookup("nonexistent").unwrap();
    assert!(entries.is_empty());
}

#[test]
fn config_requires_the_current_registry_api() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("config.toml"),
        format!("[registry]\nname = \"Acacia\"\napi_version = {REGISTRY_API_VERSION}\n"),
    )
    .unwrap();
    let reg = PackageRegistry::with_path("https://example.com", dir.path().to_path_buf());
    assert_eq!(reg.config().unwrap().registry.api_version, REGISTRY_API_VERSION);

    std::fs::write(
        dir.path().join("config.toml"),
        format!(
            "[registry]\nname = \"Acacia\"\napi_version = {}\n",
            REGISTRY_API_VERSION + 1
        ),
    )
    .unwrap();
    let error = reg.config().unwrap_err();
    assert!(error.to_string().contains(&format!("expected {REGISTRY_API_VERSION}")));
}

#[test]
fn registry_readers_reject_unknown_fields() {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    let reg = PackageRegistry::with_path("https://example.com", dir.path().to_path_buf());

    std::fs::write(
        &config_path,
        format!("unexpected = true\n[registry]\nname = \"Acacia\"\napi_version = {REGISTRY_API_VERSION}\n"),
    )
    .unwrap();
    assert!(reg.config().is_err());

    std::fs::write(
        &config_path,
        format!("[registry]\nname = \"Acacia\"\napi_version = {REGISTRY_API_VERSION}\nunexpected = true\n"),
    )
    .unwrap();
    assert!(reg.config().is_err());

    let index_dir = dir.path().join("index/pi");
    std::fs::create_dir_all(&index_dir).unwrap();
    std::fs::write(
        index_dir.join("pixel-fx"),
        r#"{"name":"pixel-fx","vers":"0.3.0","git":"https://github.com/foo/pixel-fx","tag":"v0.3.0","engine":">=0.2.0","unexpected":true}"#,
    )
    .unwrap();
    assert!(reg.lookup("pixel-fx").is_err());
}

#[test]
fn lookup_parses_ndjson() {
    let dir = tempfile::tempdir().unwrap();
    let index_dir = dir.path().join("index/pi");
    std::fs::create_dir_all(&index_dir).unwrap();
    std::fs::write(
        index_dir.join("pixel-fx"),
        r#"{"name":"pixel-fx","vers":"0.2.0","git":"https://github.com/foo/pixel-fx","tag":"v0.2.0","engine":">=0.1.0","deps":[]}
{"name":"pixel-fx","vers":"0.3.0","git":"https://github.com/foo/pixel-fx","tag":"v0.3.0","engine":">=0.2.0","deps":["shader-utils"]}
"#,
    )
    .unwrap();

    let reg = PackageRegistry::with_path("https://example.com", dir.path().to_path_buf());
    let entries = reg.lookup("pixel-fx").unwrap();
    assert_eq!(entries.len(), 2);
    assert_eq!(entries[0].vers, "0.2.0");
    assert_eq!(entries[1].vers, "0.3.0");
}

#[test]
fn resolve_picks_highest_matching() {
    let dir = tempfile::tempdir().unwrap();
    let index_dir = dir.path().join("index/pi");
    std::fs::create_dir_all(&index_dir).unwrap();
    std::fs::write(
        index_dir.join("pixel-fx"),
        r#"{"name":"pixel-fx","vers":"0.2.0","git":"https://github.com/foo/pixel-fx","tag":"v0.2.0","engine":">=0.1.0","deps":[]}
{"name":"pixel-fx","vers":"0.3.0","git":"https://github.com/foo/pixel-fx","tag":"v0.3.0","engine":">=0.2.0","deps":[]}
{"name":"pixel-fx","vers":"1.0.0","git":"https://github.com/foo/pixel-fx","tag":"v1.0.0","engine":">=0.2.0","deps":[]}
"#,
    )
    .unwrap();

    let reg = PackageRegistry::with_path("https://example.com", dir.path().to_path_buf());
    let entry = reg.resolve("pixel-fx", ">=0.2.0, <1.0.0").unwrap();
    assert!(entry.is_some());
    assert_eq!(entry.unwrap().vers, "0.3.0");
}

#[test]
fn yanked_entries_excluded() {
    let dir = tempfile::tempdir().unwrap();
    let index_dir = dir.path().join("index/pi");
    std::fs::create_dir_all(&index_dir).unwrap();
    std::fs::write(
        index_dir.join("pixel-fx"),
        r#"{"name":"pixel-fx","vers":"0.3.0","git":"https://github.com/foo/pixel-fx","tag":"v0.3.0","engine":">=0.2.0","deps":[],"yanked":true}
{"name":"pixel-fx","vers":"0.2.0","git":"https://github.com/foo/pixel-fx","tag":"v0.2.0","engine":">=0.1.0","deps":[]}
"#,
    )
    .unwrap();

    let reg = PackageRegistry::with_path("https://example.com", dir.path().to_path_buf());
    let entries = reg.lookup("pixel-fx").unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].vers, "0.2.0");
}

#[test]
fn trust_warning_http() {
    let w = check_trust_warning("foo", "http://evil.com/foo");
    assert!(w.is_some());
    assert!(w.unwrap().contains("insecure HTTP"));
}

#[test]
fn trust_warning_unknown_host() {
    let w = check_trust_warning("foo", "https://unknown-host.com/foo");
    assert!(w.is_some());
    assert!(w.unwrap().contains("unrecognized source"));
}

#[test]
fn no_warning_for_github() {
    let w = check_trust_warning("foo", "https://github.com/foo/bar");
    assert!(w.is_none());
}

#[test]
fn no_warning_for_path() {
    let w = check_trust_warning("foo", "path ../foo");
    assert!(w.is_none());
}
