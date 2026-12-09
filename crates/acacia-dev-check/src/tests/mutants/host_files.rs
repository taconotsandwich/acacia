use super::*;

#[test]
fn dep_info_reads_escaped_spaces_continuations_and_drops_target_and_external_sources() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().canonicalize().unwrap();
    fs::create_dir(root.join("target")).unwrap();
    for name in ["source file.rs", "other.rs", "target/generated.rs", "asset.txt"] {
        fs::write(root.join(name), "").unwrap();
    }
    let escaped_space = char::from(92);
    let external = tempfile::NamedTempFile::with_suffix(".rs").unwrap();
    let external = external
        .path()
        .display()
        .to_string()
        .replace(' ', &format!("{escaped_space} "));
    let continuation = [escaped_space, char::from(10)].into_iter().collect::<String>();
    let contents = format!(
        concat!(
            "target/libfixture.rmeta: source{escaped_space} file.rs {continuation}",
            "other.rs target/generated.rs asset.txt {external}"
        ),
        escaped_space = escaped_space,
        continuation = continuation,
        external = external,
    );
    assert_eq!(
        parse_dep_info(&root, &contents).unwrap(),
        BTreeSet::from([PathBuf::from("source file.rs"), PathBuf::from("other.rs")])
    );
}

#[test]
fn exclude_set_keeps_compiled_files_and_orders_only_the_remaining_sources() {
    let sources = BTreeSet::from([
        PathBuf::from("src/web.rs"),
        PathBuf::from("src/lib.rs"),
        PathBuf::from("src/apple.rs"),
        PathBuf::from("src/android.rs"),
    ]);
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().canonicalize().unwrap();
    fs::create_dir(root.join("src")).unwrap();
    for path in &sources {
        fs::write(root.join(path), "").unwrap();
    }
    let compiled = BTreeSet::from([PathBuf::from("src/lib.rs"), PathBuf::from("src/apple.rs")]);
    assert_eq!(
        exclude_set(&root, &sources, &compiled).unwrap(),
        ["src/android.rs", "src/web.rs"]
    );
}

#[test]
fn literal_exclusions_refuse_glob_metacharacters() {
    let sources = BTreeSet::from([PathBuf::from("src/[platform].rs")]);
    assert!(
        exclude_set(Path::new("."), &sources, &BTreeSet::new())
            .unwrap_err()
            .contains("glob metacharacter")
    );
}

#[test]
fn rmeta_dep_info_drops_the_library_prefix() {
    assert_eq!(
        dep_info_path(Path::new("target/debug/deps/libfixture-123.rmeta")),
        Some(PathBuf::from("target/debug/deps/fixture-123.d"))
    );
    assert_eq!(
        dep_info_path(Path::new("target/debug/deps/integration-123")),
        Some(PathBuf::from("target/debug/deps/integration-123.d"))
    );
}

#[test]
fn parent_path_aliases_use_the_compiled_file_identity_but_keep_their_spelling() {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().canonicalize().unwrap();
    for directory in ["src/a", "src/x", "other/x"] {
        fs::create_dir_all(root.join(directory)).unwrap();
    }
    for file in ["src/x/y.rs", "other/x/y.rs"] {
        fs::write(root.join(file), "").unwrap();
    }
    let sources = BTreeSet::from([
        PathBuf::from("src/a/../x/y.rs"),
        PathBuf::from("src/x/y.rs"),
        PathBuf::from("other/x/y.rs"),
    ]);
    let compiled = parse_dep_info(&root, "target/test: other/x/y.rs").unwrap();
    assert_eq!(
        exclude_set(&root, &sources, &compiled).unwrap(),
        ["src/a/../x/y.rs", "src/x/y.rs"]
    );
    let compiled = parse_dep_info(&root, "target/test: src/a/../x/y.rs other/x/y.rs").unwrap();
    assert!(exclude_set(&root, &sources, &compiled).unwrap().is_empty());
}

#[test]
fn production_is_what_a_package_ships_outside_a_test_profile() {
    for kind in [
        TargetKind::Lib,
        TargetKind::RLib,
        TargetKind::DyLib,
        TargetKind::CDyLib,
        TargetKind::StaticLib,
        TargetKind::ProcMacro,
        TargetKind::Bin,
    ] {
        assert!(is_production(std::slice::from_ref(&kind), false), "{kind:?}");
        assert!(!is_production(std::slice::from_ref(&kind), true), "{kind:?} under test");
    }
    for kind in [
        TargetKind::Test,
        TargetKind::Bench,
        TargetKind::Example,
        TargetKind::CustomBuild,
    ] {
        assert!(!is_production(std::slice::from_ref(&kind), false), "{kind:?}");
    }
    assert!(is_production(&[TargetKind::CustomBuild, TargetKind::Lib], false));
}
