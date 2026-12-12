use super::*;

fn fixture(root: &Path) {
    for relative in [
        "Cargo.toml",
        "crates/acacia-project/src/lib.rs",
        "vendor/acl/includes/acl/version.h",
        "assets/engine.atl",
        "target/large-build",
        "worktree/other/Cargo.toml",
        "crates/x/caches/state",
        "vendor/.repos/acl.git/objects/cache",
        "vendor/.staging/temporary",
        "vendor/acl/.git/HEAD",
        ".cache/build",
        ".codegraph/index",
    ] {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, relative).unwrap();
    }
    capture::write(
        &root.join(ENGINE_IDENTITY_FILE),
        &acacia_engine_identity::EngineBuildIdentity::new("0.1.0".into(), "1".repeat(40), false).unwrap(),
    )
    .unwrap();
}

fn snapshot(root: &Path, destination: &Path) -> PathBuf {
    let root = root.canonicalize().unwrap();
    let destination = destination.canonicalize().unwrap();
    let engine = destination.join("engine");
    let (engine, files) = retain(&root, &engine).unwrap();
    let host = destination.join(host_name());
    fs::write(&host, "retained host payload").unwrap();
    let snapshot = Snapshot {
        version: VERSION,
        engine: EngineSource {
            root: PathBuf::from("engine"),
            ..engine
        },
        files,
        host_sha256: hash_file(&host).unwrap().to_string(),
    };
    fs::write(destination.join("source.json"), serde_json::to_vec(&snapshot).unwrap()).unwrap();
    host
}

#[test]
fn retained_host_remains_valid_after_the_original_source_is_removed() {
    let original = tempfile::tempdir().unwrap();
    fixture(original.path());
    let destination = tempfile::tempdir().unwrap();
    let host = snapshot(original.path(), destination.path());
    fs::write(original.path().join("Cargo.toml"), "later revision").unwrap();
    original.close().unwrap();
    assert_eq!(retained_host(destination.path()).unwrap(), host);
    assert_eq!(
        fs::read_to_string(destination.path().join("engine/assets/engine.atl")).unwrap(),
        "assets/engine.atl"
    );
    assert_eq!(
        fs::read_to_string(destination.path().join("engine/vendor/acl/includes/acl/version.h")).unwrap(),
        "vendor/acl/includes/acl/version.h"
    );
}

#[test]
fn unsupported_retained_snapshot_version_is_rejected() {
    let original = tempfile::tempdir().unwrap();
    fixture(original.path());
    let destination = tempfile::tempdir().unwrap();
    snapshot(original.path(), destination.path());
    let path = destination.path().join("source.json");
    let mut snapshot: Snapshot = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    snapshot.version = VERSION + 1;
    fs::write(&path, serde_json::to_vec(&snapshot).unwrap()).unwrap();
    assert_eq!(
        retained_host(destination.path()).unwrap_err(),
        "retained benchmark host or engine source changed"
    );
}

#[test]
fn retained_source_excludes_build_worktree_and_repository_caches() {
    let original = tempfile::tempdir().unwrap();
    fixture(original.path());
    let destination = tempfile::tempdir().unwrap();
    snapshot(original.path(), destination.path());
    for relative in [
        "target",
        "worktree",
        "crates/x/caches",
        "vendor/.repos",
        "vendor/.staging",
        "vendor/acl/.git",
        ".cache",
        ".codegraph",
    ] {
        assert!(
            !destination.path().join("engine").join(relative).exists(),
            "retained cache {relative}"
        );
    }
}

#[test]
fn changed_retained_source_and_host_are_rejected() {
    for change_host in [false, true] {
        let original = tempfile::tempdir().unwrap();
        fixture(original.path());
        let destination = tempfile::tempdir().unwrap();
        let host = snapshot(original.path(), destination.path());
        let changed = if change_host {
            host
        } else {
            destination.path().join("engine/Cargo.toml")
        };
        fs::write(changed, "changed retained payload").unwrap();
        assert!(
            retained_host(destination.path())
                .unwrap_err()
                .contains("host or engine source changed")
        );
    }
}

#[test]
fn unexpected_source_files_are_rejected() {
    let original = tempfile::tempdir().unwrap();
    fixture(original.path());
    let destination = tempfile::tempdir().unwrap();
    snapshot(original.path(), destination.path());
    fs::write(destination.path().join("engine/unexpected.rs"), "new source").unwrap();
    assert!(
        retained_host(destination.path())
            .unwrap_err()
            .contains("host or engine source changed")
    );
}

#[test]
fn retained_host_survives_relocation_and_checks_its_new_source_tree() {
    let original = tempfile::tempdir().unwrap();
    fixture(original.path());
    let destination = tempfile::tempdir().unwrap();
    snapshot(original.path(), destination.path());
    let parent = tempfile::tempdir().unwrap();
    let relocated = parent.path().join("relocated");
    fs::rename(destination.path(), &relocated).unwrap();
    let relocated = relocated.canonicalize().unwrap();
    assert_eq!(retained_host(&relocated).unwrap(), relocated.join(host_name()));
    fs::write(relocated.join("engine/Cargo.toml"), "changed").unwrap();
    assert!(retained_host(&relocated).is_err());
}
