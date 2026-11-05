use std::{collections::BTreeSet, fs, path::Path, process::Command};

use super::enumerate;

fn git(root: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(root)
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?} failed with {status}");
}

#[test]
fn an_untracked_nested_repository_contributes_no_source_file() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    git(root, &["init", "--quiet"]);
    fs::write(root.join("tracked.rs"), "").unwrap();
    git(root, &["add", "tracked.rs"]);
    fs::write(root.join("untracked.rs"), "").unwrap();
    let nested = root.join("worktree/feature/lane");
    fs::create_dir_all(&nested).unwrap();
    git(&nested, &["init", "--quiet"]);
    fs::write(nested.join("inner.rs"), "").unwrap();

    let files = enumerate(
        root,
        ["--", "."],
        "list sources",
        "source path is not UTF-8",
        Command::output,
        Some,
    )
    .unwrap();

    assert_eq!(
        files,
        BTreeSet::from(["tracked.rs".to_owned(), "untracked.rs".to_owned()])
    );
}
