use super::*;

fn git(root: &Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .current_dir(root)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .expect("run git");
    assert!(status.success(), "git {args:?} failed");
}

/// A committed repository with one package and files outside it.
fn committed_workspace() -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    std::fs::create_dir_all(root.join("crates/alpha/src")).unwrap();
    std::fs::create_dir_all(root.join("external/ui")).unwrap();
    std::fs::write(
        root.join("crates/alpha/src/lib.rs"),
        b"pub fn value() -> u8 { 1 }\n",
    )
    .unwrap();
    std::fs::write(
        root.join("external/ui/theme.slint"),
        b"export component Theme {}\n",
    )
    .unwrap();
    std::fs::write(root.join("external/ui/fixture.bin"), b"\0baseline").unwrap();
    for args in [
        &["init"][..],
        &["config", "user.email", "test@example.com"],
        &["config", "user.name", "Kani Test"],
        &["config", "commit.gpgsign", "false"],
        &["add", "."],
        &["commit", "-m", "workspace"],
    ] {
        git(root, args);
    }
    temp
}

#[test]
fn whole_tree_fingerprint_follows_files_added_outside_a_package() {
    let temp = committed_workspace();
    let root = temp.path();
    let first = whole_tree_source_identity(root).unwrap();

    std::fs::write(
        root.join("external/ui/new_panel.slint"),
        b"export component NewPanel {}\n",
    )
    .unwrap();
    assert_eq!(
        first,
        whole_tree_source_identity(root).unwrap(),
        "a file Git does not track is not a source input"
    );

    git(root, &["add", "external/ui/new_panel.slint"]);
    assert_ne!(
        first,
        whole_tree_source_identity(root).unwrap(),
        "new authored inputs outside the package directory must change the source identity"
    );
}

#[test]
fn whole_tree_fingerprint_distinguishes_dirty_binary_contents() {
    let temp = committed_workspace();
    let root = temp.path();
    let binary = root.join("external/ui/fixture.bin");

    std::fs::write(&binary, b"\0first-dirty-content").unwrap();
    let first = whole_tree_source_identity(root).unwrap();
    std::fs::write(&binary, b"\0second-dirty-content").unwrap();

    assert_ne!(
        first,
        whole_tree_source_identity(root).unwrap(),
        "two non-HEAD binary revisions must not collapse to Git's generic binary diff marker"
    );
}
