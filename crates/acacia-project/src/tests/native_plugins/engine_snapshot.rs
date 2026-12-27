use std::{fs, path::Path, process::Command};

use super::{EngineSnapshotError, inventory, retain};

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

fn write(root: &Path, relative: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, relative).unwrap();
}

/// A committed checkout: `tracked` are committed, `untracked` are not, and
/// `vendor/untracked/header.h` is an ignored `vendor/` directory in a worktree.
pub(crate) fn checkout(root: &Path, tracked: &[&str], untracked: &[&str]) {
    git(root, &["init", "--ref-format=files"]);
    git(root, &["config", "user.name", "Engine snapshot test"]);
    git(root, &["config", "user.email", "snapshot@example.invalid"]);
    git(root, &["config", "commit.gpgsign", "false"]);
    fs::write(root.join(".gitignore"), "vendor/\n").unwrap();
    fs::create_dir_all(root.join("crates/acacia-engine-identity")).unwrap();
    fs::write(
        root.join("crates/acacia-engine-identity/Cargo.toml"),
        "[package]\nname = \"acacia-engine-identity\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    for relative in tracked {
        write(root, relative);
    }
    git(root, &["add", "."]);
    git(root, &["commit", "-m", "engine"]);
    for relative in untracked {
        write(root, relative);
    }
    write(root, "vendor/untracked/header.h");
}

#[test]
fn a_tracked_file_under_a_target_directory_is_retained() {
    let source = tempfile::tempdir().unwrap();
    checkout(source.path(), &["crates/x/src/runtime/target/ownership.rs"], &[]);
    let destination = tempfile::tempdir().unwrap();
    let retained = retain(source.path(), &destination.path().join("engine")).unwrap();
    assert!(
        retained
            .files
            .contains_key(Path::new("crates/x/src/runtime/target/ownership.rs"))
    );
    assert!(
        destination
            .path()
            .join("engine/crates/x/src/runtime/target/ownership.rs")
            .is_file()
    );
}

#[test]
fn untracked_files_and_build_outputs_are_not_retained() {
    let source = tempfile::tempdir().unwrap();
    checkout(
        source.path(),
        &["Cargo.toml"],
        &["target/large-build", "worktree/other/Cargo.toml", "scratch.rs"],
    );
    let destination = tempfile::tempdir().unwrap();
    let engine = destination.path().join("engine");
    retain(source.path(), &engine).unwrap();
    for relative in ["target", "worktree", "scratch.rs"] {
        assert!(!engine.join(relative).exists(), "retained {relative}");
    }
    assert!(engine.join("Cargo.toml").is_file());
}

#[test]
fn untracked_vendor_is_not_retained() {
    let source = tempfile::tempdir().unwrap();
    checkout(source.path(), &["Cargo.toml"], &[]);
    for relative in [
        "vendor/.repos/fixture.git/objects/cache",
        "vendor/.staging/temporary",
        "vendor/untracked/.git/HEAD",
    ] {
        write(source.path(), relative);
    }
    let destination = tempfile::tempdir().unwrap();
    let engine = destination.path().join("engine");
    let retained = retain(source.path(), &engine).unwrap();
    assert!(!engine.join("vendor").exists());
    assert!(!retained.files.keys().any(|path| path.starts_with(Path::new("vendor"))));
    assert!(engine.join("Cargo.toml").is_file());
}

#[test]
fn working_tree_content_of_a_tracked_file_is_retained() {
    let source = tempfile::tempdir().unwrap();
    checkout(source.path(), &["Cargo.toml"], &[]);
    fs::write(source.path().join("Cargo.toml"), "edited").unwrap();
    let destination = tempfile::tempdir().unwrap();
    let engine = destination.path().join("engine");
    let retained = retain(source.path(), &engine).unwrap();
    assert!(retained.identity.is_dirty());
    assert_eq!(fs::read_to_string(engine.join("Cargo.toml")).unwrap(), "edited");
}

#[test]
fn a_deleted_tracked_file_fails_the_inventory() {
    let source = tempfile::tempdir().unwrap();
    checkout(source.path(), &["Cargo.toml", "src/lib.rs"], &[]);
    fs::remove_file(source.path().join("src/lib.rs")).unwrap();
    assert!(matches!(
        inventory(source.path()),
        Err(EngineSnapshotError::MissingTrackedFile { path }) if path == Path::new("src/lib.rs")
    ));
}

#[test]
fn a_checkout_without_vendor_is_retained() {
    let source = tempfile::tempdir().unwrap();
    checkout(source.path(), &["Cargo.toml"], &[]);
    fs::remove_dir_all(source.path().join("vendor")).unwrap();
    let files = inventory(source.path()).unwrap();
    assert!(files.contains_key(Path::new("Cargo.toml")));
    let destination = tempfile::tempdir().unwrap();
    let engine = destination.path().join("engine");
    retain(source.path(), &engine).unwrap();
    assert!(engine.join("Cargo.toml").is_file());
    assert!(!engine.join("vendor").exists());
}

#[test]
fn a_tree_without_git_is_retained_whole() {
    let source = tempfile::tempdir().unwrap();
    write(source.path(), "target/kept");
    write(source.path(), "a/b.rs");
    assert_eq!(
        inventory(source.path())
            .unwrap()
            .keys()
            .map(|path| path.to_str().unwrap())
            .collect::<Vec<_>>(),
        ["a/b.rs", "target/kept"]
    );
}

#[test]
fn retaining_into_an_existing_directory_fails() {
    let source = tempfile::tempdir().unwrap();
    checkout(source.path(), &["Cargo.toml"], &[]);
    let destination = tempfile::tempdir().unwrap();
    assert!(matches!(
        retain(source.path(), destination.path()),
        Err(EngineSnapshotError::Create { .. })
    ));
}
