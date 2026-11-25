use std::{collections::BTreeSet, fs, path::Path, process::Command};

use super::enumerate;

fn git(root: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(root)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?} failed with {status}");
}

#[test]
fn only_the_index_names_source_files() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    git(root, &["init", "--quiet"]);
    fs::write(root.join("tracked.rs"), "").unwrap();
    git(root, &["add", "tracked.rs"]);
    fs::write(root.join("intended.rs"), "").unwrap();
    git(root, &["add", "--intent-to-add", "intended.rs"]);
    fs::write(root.join("untracked.rs"), "").unwrap();
    let nested = root.join("worktree/feature/lane");
    fs::create_dir_all(&nested).unwrap();
    git(&nested, &["init", "--quiet"]);
    fs::write(nested.join("inner.rs"), "").unwrap();
    let list = || {
        enumerate(
            root,
            ["--", "."],
            "list sources",
            "source path is not UTF-8",
            Command::output,
            Some,
        )
        .unwrap()
    };

    let files = list();
    assert_eq!(
        files,
        BTreeSet::from(["intended.rs".to_owned(), "tracked.rs".to_owned()])
    );

    // Exclude rules differ per machine, so they must not change the answer.
    let info = root.join(".git/info");
    fs::create_dir_all(&info).unwrap();
    fs::write(info.join("exclude"), "*.rs\n").unwrap();
    assert_eq!(list(), files);
}
