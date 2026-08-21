use super::*;

#[test]
fn load_returns_empty_when_file_absent() {
    let dir = tempfile::tempdir().unwrap();
    let paths = AcaciaPaths::from_root(dir.path().join("user"));
    let overrides = LocalOverrides::load_from_paths(dir.path(), &paths).unwrap();
    assert!(overrides.overrides.is_empty());
}

#[test]
fn project_local_override_file_is_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let paths = AcaciaPaths::from_root(dir.path().join("user"));
    std::fs::write(
        dir.path().join("acacia.local.toml"),
        "[overrides]\npixel-fx = { path = \"../pixel-fx\" }\n",
    )
    .unwrap();

    let overrides = LocalOverrides::load_from_paths(dir.path(), &paths).unwrap();

    assert!(overrides.overrides.is_empty());
}

#[test]
fn load_parses_overrides() {
    let dir = tempfile::tempdir().unwrap();
    let paths = AcaciaPaths::from_root(dir.path().join("user"));
    let overrides_path = paths.package_overrides_file(dir.path());
    std::fs::create_dir_all(overrides_path.parent().unwrap()).unwrap();
    std::fs::write(
        overrides_path,
        r#"
[overrides]
pixel-fx = { path = "../pixel-fx" }
ui-toolkit = { path = "../ui-toolkit" }
"#,
    )
    .unwrap();

    let overrides = LocalOverrides::load_from_paths(dir.path(), &paths).unwrap();
    assert_eq!(overrides.overrides.len(), 2);
    assert_eq!(
        overrides.get("pixel-fx").unwrap(),
        dir.path().join("../pixel-fx")
    );
    assert_eq!(
        overrides.get("ui-toolkit").unwrap(),
        dir.path().join("../ui-toolkit")
    );
}

#[test]
fn get_returns_none_for_missing() {
    let overrides = LocalOverrides::default();
    assert!(overrides.get("nonexistent").is_none());
}

#[test]
fn ensure_file_creates_a_stable_non_destructive_template() {
    let dir = tempfile::tempdir().unwrap();
    let paths = AcaciaPaths::from_root(dir.path().join("user"));
    let expected = LocalOverrides::file_path_from_paths(dir.path(), &paths);

    let created = LocalOverrides::ensure_file_from_paths(dir.path(), &paths).unwrap();
    assert_eq!(created, expected);
    assert_eq!(std::fs::read_to_string(&created).unwrap(), "[overrides]\n");

    std::fs::write(&created, "[overrides]\nfoo = { path = '../foo' }\n").unwrap();
    let returned = LocalOverrides::ensure_file_from_paths(dir.path(), &paths).unwrap();
    assert_eq!(returned, created);
    assert_eq!(
        std::fs::read_to_string(returned).unwrap(),
        "[overrides]\nfoo = { path = '../foo' }\n"
    );
}
