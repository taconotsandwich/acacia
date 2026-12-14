use super::*;
use acacia_pkg::lockfile::LOCKFILE_VERSION;

fn file(bytes: &[u8]) -> ProjectTreeEntry {
    ProjectTreeEntry::File {
        byte_length: bytes.len() as u64,
        digest: crate::executable_artifact::ContentDigest::from_bytes(bytes),
    }
}

fn snapshot(entries: impl IntoIterator<Item = (&'static str, ProjectTreeEntry)>) -> ProjectTreeSnapshot {
    ProjectTreeSnapshot {
        entries: entries
            .into_iter()
            .map(|(path, entry)| (path.to_owned(), entry))
            .collect(),
    }
}

#[test]
fn reviewed_lock_renderer_uses_canonical_shape_and_escaping() {
    let rendered = render_reviewed_lock(&[ReviewedLockEntry {
        name: "alpha".to_owned(),
        version: "1.0.0".to_owned(),
        source: "git+C:\\registry\\\"alpha\"?tag=v1.0.0".to_owned(),
        commit: "0123456789abcdef".to_owned(),
        dependencies: vec!["shared".to_owned()],
    }])
    .expect("reviewed lock must render");
    assert_eq!(
        rendered,
        format!(
            concat!(
                "version = {}\n\n[[package]]\nname = \"alpha\"\nversion = \"1.0.0\"\nsource = \"git+C:\\\\registry\\\\\\\"alpha\\\"?tag=v1.0.0\"\ncommit = \"0123456789abcdef\"\ndependencies = [\"shared\"]\n"
            ),
            LOCKFILE_VERSION
        )
    );
}

#[test]
fn reviewed_lock_renderer_rejects_unreviewed_ordering() {
    let entry = |name: &str| ReviewedLockEntry {
        name: name.to_owned(),
        version: "1.0.0".to_owned(),
        source: format!("git+registry/{name}?tag=v1.0.0"),
        commit: "0123456789abcdef".to_owned(),
        dependencies: Vec::new(),
    };
    let error =
        render_reviewed_lock(&[entry("beta"), entry("alpha")]).expect_err("noncanonical reviewed ordering must fail");
    assert!(error.contains("not strictly sorted"), "{error}");
}

#[test]
fn publication_delta_rejects_unreviewed_source_mutation() {
    let before = snapshot([
        ("acacia.toml", file(b"before")),
        (".c11-local-registry", ProjectTreeEntry::Directory),
    ]);
    let after = snapshot([
        ("acacia.toml", file(b"after")),
        (".c11-local-registry", ProjectTreeEntry::Directory),
        (
            "packages.lock",
            file(format!("version = {LOCKFILE_VERSION}\n").as_bytes()),
        ),
    ]);
    let error =
        validate_publication_delta(&before, &after, &["packages.lock"]).expect_err("source mutation must be rejected");
    assert!(error.contains("acacia.toml"), "{error}");
}

#[test]
fn publication_delta_accepts_only_the_exact_reviewed_roots() {
    let before = snapshot([("acacia.toml", file(b"same"))]);
    let after = snapshot([
        ("acacia.toml", file(b"same")),
        (
            "packages.lock",
            file(format!("version = {LOCKFILE_VERSION}\n").as_bytes()),
        ),
        ("caches", ProjectTreeEntry::Directory),
        ("caches/packages", ProjectTreeEntry::Directory),
        ("caches/packages/alpha", ProjectTreeEntry::Directory),
        ("caches/packages/alpha/package.toml", file(b"[package]\n")),
    ]);
    assert_eq!(
        validate_publication_delta(&before, &after, &["caches", "packages.lock"])
            .expect("reviewed roots must be accepted"),
        BTreeSet::from(["caches".to_owned(), "packages.lock".to_owned()])
    );
}

#[test]
fn project_tree_capture_rejects_excess_entries_before_collection() {
    let root = tempfile::tempdir().unwrap();
    for name in ["a", "b", "c"] {
        fs::write(root.path().join(name), b"x").unwrap();
    }
    let canonical = root.path().canonicalize().unwrap();
    let error = capture_project_tree_with_limits(
        &canonical,
        InventoryLimits {
            max_depth_below_root: 4,
            max_encountered_entries: 2,
            max_regular_file_bytes: 16,
        },
    )
    .unwrap_err();
    assert!(error.contains("encountered 3 entries"), "{error}");
}

#[test]
fn project_tree_capture_rejects_deep_and_aggregate_oversized_trees() {
    let deep = tempfile::tempdir().unwrap();
    fs::create_dir(deep.path().join("a")).unwrap();
    fs::create_dir(deep.path().join("a/b")).unwrap();
    let deep_root = deep.path().canonicalize().unwrap();
    let depth_error = capture_project_tree_with_limits(
        &deep_root,
        InventoryLimits {
            max_depth_below_root: 1,
            max_encountered_entries: 8,
            max_regular_file_bytes: 16,
        },
    )
    .unwrap_err();
    assert!(depth_error.contains("depth 2"), "{depth_error}");

    let oversized = tempfile::tempdir().unwrap();
    fs::write(oversized.path().join("a"), b"abc").unwrap();
    fs::write(oversized.path().join("b"), b"def").unwrap();
    let oversized_root = oversized.path().canonicalize().unwrap();
    let byte_error = capture_project_tree_with_limits(
        &oversized_root,
        InventoryLimits {
            max_depth_below_root: 1,
            max_encountered_entries: 8,
            max_regular_file_bytes: 5,
        },
    )
    .unwrap_err();
    assert!(byte_error.contains("regular-file bytes 6"), "{byte_error}");
}
