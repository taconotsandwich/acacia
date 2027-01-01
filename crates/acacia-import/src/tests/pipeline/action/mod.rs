use super::*;

#[cfg(windows)]
#[test]
fn project_keys_normalize_platform_separators() {
    let asset_root = Path::new(r"C:\project\assets");
    let input = asset_root.join(r"nested\optional.meta");
    assert_eq!(
        project_key_for_input(&input, asset_root).unwrap().as_str(),
        "project://assets/nested/optional.meta"
    );
}

#[cfg(not(windows))]
#[test]
fn project_keys_reject_unix_backslash_collisions() {
    let asset_root = Path::new("/project/assets");
    let slash = asset_root.join("nested/optional.meta");
    let backslash = asset_root.join(r"nested\optional.meta");
    assert_eq!(
        project_key_for_input(&slash, asset_root).unwrap().as_str(),
        "project://assets/nested/optional.meta"
    );
    let error =
        project_key_for_input(&backslash, asset_root).expect_err("Unix backslash name must not alias a path separator");
    assert!(error.to_string().contains("contains a backslash"));
}

#[cfg(unix)]
#[test]
fn missing_input_rejects_symlink_escape() {
    let temp = tempfile::tempdir().unwrap();
    let asset_root = temp.path().canonicalize().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let link = asset_root.join("link");
    std::os::unix::fs::symlink(outside.path(), &link).unwrap();

    let error = canonical_missing_input(&link.join("missing.meta"), &asset_root, "additional source input")
        .expect_err("an input cannot escape through a symlinked ancestor");
    assert!(error.to_string().contains("escapes asset root"));
}

#[cfg(unix)]
#[test]
fn existing_input_rejects_symlink_escape() {
    let temp = tempfile::tempdir().unwrap();
    let asset_root = temp.path().canonicalize().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let outside_file = outside.path().join("outside.bin");
    std::fs::write(&outside_file, b"outside").unwrap();
    let link = asset_root.join("linked.bin");
    std::os::unix::fs::symlink(&outside_file, &link).unwrap();

    let error = canonical_existing_input(&link, &asset_root, "primary source")
        .expect_err("an existing input cannot escape through a symlink");
    assert!(error.to_string().contains("outside asset root"));
}

#[cfg(target_os = "macos")]
#[test]
fn macos_system_aliases_resolve_to_one_action_input_identity() {
    let temp = tempfile::tempdir_in("/tmp").unwrap();
    let alias_root = temp.path().to_path_buf();
    let asset_root = alias_root.canonicalize().unwrap();
    assert_ne!(alias_root, asset_root);
    assert_eq!(canonical_asset_root(&alias_root).unwrap(), asset_root);

    let source = asset_root.join("source.bin");
    std::fs::write(&source, b"source").unwrap();
    let alias_source = alias_root.join("source.bin");
    assert_eq!(
        canonical_existing_input(&alias_source, &asset_root, "primary source").unwrap(),
        source
    );

    let expected_key = AssetKey::project("assets/source.bin").unwrap();
    let (source_key, digest) = materialize_source_input(&alias_source, &asset_root, &SourceHashes::default()).unwrap();
    assert_eq!(source_key, expected_key);
    assert_eq!(digest, Some(acacia_asset::hash_file(&source).unwrap()));
    assert_eq!(
        project_key_for_declared_input(&alias_source, &asset_root).unwrap(),
        expected_key
    );

    let alias_missing = alias_root.join("optional.meta");
    let expected_missing_key = AssetKey::project("assets/optional.meta").unwrap();
    let (missing_key, digest) =
        materialize_source_input(&alias_missing, &asset_root, &SourceHashes::default()).unwrap();
    assert_eq!(missing_key, expected_missing_key);
    assert_eq!(digest, None);
    assert_eq!(
        project_key_for_declared_input(&alias_missing, &asset_root).unwrap(),
        expected_missing_key
    );
}

#[cfg(unix)]
#[test]
fn existing_inputs_must_be_regular_files() {
    let temp = tempfile::tempdir().unwrap();
    let asset_root = temp.path().canonicalize().unwrap();
    let socket = asset_root.join("input.sock");
    let _listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();

    let primary_error = canonical_existing_input(&socket, &asset_root, "primary source")
        .expect_err("socket cannot be a primary source");
    assert!(primary_error.to_string().contains("must be a regular file"));

    let additional_error = materialize_source_input(&socket, &asset_root, &SourceHashes::default())
        .expect_err("socket cannot be an additional source");
    assert!(additional_error.to_string().contains("must be a regular file"));
}

#[test]
fn missing_input_requires_a_directory_ancestor() {
    let temp = tempfile::tempdir().unwrap();
    let asset_root = temp.path().canonicalize().unwrap();
    let regular_file = asset_root.join("not-a-directory");
    std::fs::write(&regular_file, b"file").unwrap();

    let error = canonical_missing_input(
        &regular_file.join("optional.meta"),
        &asset_root,
        "additional source input",
    )
    .expect_err("a missing input cannot descend from a regular file");
    assert!(error.to_string().contains("must be a directory"));
}

#[test]
fn action_inputs_require_absolute_normalized_paths() {
    let temp = tempfile::tempdir().unwrap();
    let asset_root = temp.path().canonicalize().unwrap();
    for path in [PathBuf::from("relative.bin"), asset_root.join("nested/../source.bin")] {
        let error = canonical_existing_input(&path, &asset_root, "primary source")
            .expect_err("noncanonical spelling must be rejected");
        assert!(error.to_string().contains("absolute normalized path"));
    }
}

#[test]
fn a_key_is_of_a_path_only_when_making_it_would_give_the_same() {
    for (key, path) in [
        ("project://assets/a.bin", "assets/a.bin"),
        ("project://assets/a.bin", "assets/b.bin"),
        ("project://assets/a.bin#part", "assets/a.bin"),
        ("builtin://assets/a.bin", "assets/a.bin"),
    ] {
        let key = AssetKey::parse(key).unwrap();
        assert_eq!(
            is_key_of(&key, path),
            AssetKey::project(path).unwrap() == key,
            "{key} and {path}"
        );
    }
}

#[test]
fn a_request_is_refused_when_its_source_has_another_key() {
    let temp = tempfile::tempdir().unwrap();
    let asset_root = temp.path().canonicalize().unwrap();
    let source = asset_root.join("source.bin");
    std::fs::write(&source, b"source").unwrap();
    let request = |key: &str| {
        let (id, key) = (AssetId::new(), AssetKey::project(key).unwrap());
        ImportAnalyzeRequest::new(
            id,
            key.clone(),
            source.to_string_lossy(),
            asset_root.to_string_lossy(),
            acacia_asset::ImporterSettings::empty(),
            acacia_asset::ImportTarget::default(),
            BTreeMap::from([(key, id)]),
        )
        .unwrap()
    };

    let validated = validate_action_request(&request("assets/source.bin")).unwrap();
    assert_eq!(validated.primary_key.as_str(), "project://assets/source.bin");
    let error = validate_action_request(&request("assets/other.bin"))
        .err()
        .expect("the source is not at the declared key");
    assert!(error.to_string().contains("not declared key"));
}
