use super::*;

#[test]
fn cargo_manifest_arguments_preserve_unicode_spaces_and_spelling() {
    let path = Utf8Path::new("遊戲 workspace/./Cargo.toml");
    let command = cargo_metadata_command(&super::super::super::workspace_root(), path, "aarch64-apple-darwin").unwrap();
    let args = command.get_args().collect::<Vec<_>>();
    assert!(
        args.windows(2)
            .any(|pair| { pair[0] == "--manifest-path" && pair[1] == path.as_std_path().as_os_str() })
    );
}

#[test]
fn cargo_package_matching_keeps_canonical_and_missing_path_semantics() {
    let directory = tempfile::tempdir().unwrap();
    let root = cargo_path(directory.path()).unwrap().join("遊戲 workspace");
    let manifest = root.join("Cargo.toml");
    let mut metadata = metadata(&[("fixture-id", "fixture")], &[]);
    metadata.packages[0].manifest_path = manifest.clone();

    assert_eq!(
        package_id(&metadata, &manifest, "fixture").unwrap(),
        metadata.packages[0].id
    );
    std::fs::create_dir_all(root.join("nested")).unwrap();
    std::fs::write(&manifest, "").unwrap();
    assert_eq!(
        package_id(&metadata, &root.join("nested/../Cargo.toml"), "fixture").unwrap(),
        metadata.packages[0].id
    );
    assert!(package_id(&metadata, &root.join("other.toml"), "fixture").is_err());
}

#[cfg(unix)]
#[test]
fn cargo_paths_keep_native_backslashes_and_symlink_identity() {
    let directory = tempfile::tempdir().unwrap();
    let root = cargo_path(directory.path()).unwrap();
    let crate_dir = root.join(r"遊戲\workspace with spaces");
    std::fs::create_dir(&crate_dir).unwrap();
    let manifest = crate_dir.join("Cargo.toml");
    std::fs::write(&manifest, "").unwrap();
    let alias = root.join("linked workspace");
    std::os::unix::fs::symlink(&crate_dir, &alias).unwrap();

    let mut metadata = metadata(&[("fixture-id", "fixture")], &[]);
    metadata.packages[0].manifest_path = manifest;
    assert_eq!(
        package_id(&metadata, &alias.join("Cargo.toml"), "fixture").unwrap(),
        metadata.packages[0].id
    );
    let command = plugin_metadata_command(
        &super::super::super::workspace_root(),
        &crate_dir,
        &toml::Value::Table(Default::default()),
        &Default::default(),
        "aarch64-apple-darwin",
        false,
    )
    .unwrap();
    assert_eq!(command.get_current_dir(), Some(crate_dir.as_std_path()));
    let args = command.get_args().collect::<Vec<_>>();
    assert!(args.windows(2).any(|pair| {
        pair[0] == "--manifest-path" && pair[1] == crate_dir.join("Cargo.toml").as_std_path().as_os_str()
    }));
}

#[cfg(unix)]
#[test]
fn cargo_paths_reject_non_utf8_before_command_construction() {
    use std::os::unix::ffi::OsStrExt;

    let path = Path::new(std::ffi::OsStr::from_bytes(b"workspace-\xff/Cargo.toml"));
    let error = cargo_path(path).unwrap_err();
    assert!(
        matches!(
            error,
            BuildError::Host(ref inner)
                if matches!(
                    inner.as_ref(),
                    crate::error::HostBuildError::NonUtf8CargoPath { path: err_path }
                        if err_path == path
                )
        ),
        "unexpected error: {error:?}"
    );
}
