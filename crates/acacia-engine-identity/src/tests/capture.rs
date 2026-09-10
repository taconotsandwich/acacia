use std::{fs, path::Path, process::Command, string::String};

use crate::{capture, EngineBuildIdentity, ENGINE_IDENTITY_FILE};

fn git(root: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().into()
}

fn repository() -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    git(root, &["init"]);
    git(root, &["config", "user.name", "Engine identity test"]);
    git(root, &["config", "user.email", "identity@example.invalid"]);
    git(root, &["config", "commit.gpgsign", "false"]);
    fs::create_dir_all(root.join("crates/acacia-engine-identity")).unwrap();
    fs::write(
        root.join("crates/acacia-engine-identity/Cargo.toml"),
        "[package]\nname = \"acacia-engine-identity\"\nversion = \"0.2.0\"\n",
    )
    .unwrap();
    fs::write(root.join(".gitignore"), "target/\n").unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-m", "engine"]);
    temp
}

#[test]
fn captures_clean_staged_unstaged_and_untracked_engine_changes() {
    let temp = repository();
    let root = temp.path();
    let clean = capture::from_source(root).unwrap();
    assert_eq!(clean.commit(), git(root, &["rev-parse", "HEAD"]));
    assert_eq!(clean.version(), "0.2.0");
    assert!(!clean.is_dirty());
    fs::create_dir(root.join("target")).unwrap();
    fs::write(root.join("target/output"), "ignored").unwrap();
    assert_eq!(capture::from_source(root).unwrap(), clean);
    fs::write(root.join("new.rs"), "new source").unwrap();
    assert!(capture::from_source(root).unwrap().is_dirty());
    git(root, &["add", "new.rs"]);
    assert!(capture::from_source(root).unwrap().is_dirty());
    git(root, &["commit", "-m", "new source"]);
    fs::write(root.join("new.rs"), "changed source").unwrap();
    assert!(capture::from_source(root).unwrap().is_dirty());
    assert!(capture::require_unchanged(root, &clean).is_err());
}

#[test]
fn worktree_uses_its_own_head_and_dirty_state() {
    let repo = repository();
    let parent = tempfile::tempdir().unwrap();
    let tree = parent.path().join("engine");
    git(
        repo.path(),
        &[
            "worktree",
            "add",
            "-b",
            "engine-test",
            tree.to_str().unwrap(),
        ],
    );
    git(&tree, &["commit", "--allow-empty", "-m", "worktree"]);
    let identity = capture::from_source(&tree).unwrap();
    assert_eq!(identity.commit(), git(&tree, &["rev-parse", "HEAD"]));
    assert_ne!(
        identity.commit(),
        capture::from_source(repo.path()).unwrap().commit()
    );
    assert!(!identity.is_dirty());
}

#[test]
fn exported_identity_survives_without_git_and_is_not_taken_from_a_parent_repo() {
    let repo = repository();
    let export = repo.path().join("export");
    fs::create_dir(&export).unwrap();
    assert!(capture::from_source(&export).is_err());
    let identity = EngineBuildIdentity::new("0.1.0".into(), "c".repeat(40), false).unwrap();
    capture::write(&export.join(ENGINE_IDENTITY_FILE), &identity).unwrap();
    assert_eq!(capture::from_source(&export).unwrap(), identity);
    fs::write(export.join(ENGINE_IDENTITY_FILE), "{}").unwrap();
    assert!(capture::from_source(&export).is_err());
}

#[test]
fn command_input_is_stable_only_until_the_next_source_invocation() {
    fn invocation(root: &Path) -> (EngineBuildIdentity, Command) {
        let identity = capture::from_source(root).unwrap();
        let mut command = Command::new("cargo");
        capture::configure(&mut command, &identity).unwrap();
        (identity, command)
    }
    fn supplied(command: &Command) -> EngineBuildIdentity {
        let encoded = command
            .get_envs()
            .find(|(key, _)| *key == crate::ENGINE_IDENTITY_ENV)
            .and_then(|(_, value)| value)
            .unwrap();
        serde_json::from_str(encoded.to_str().unwrap()).unwrap()
    }
    let repository = repository();
    let root = repository.path();
    let (clean, original) = invocation(root);
    assert_eq!(supplied(&original), clean);
    assert_eq!(supplied(&invocation(root).1), clean);

    fs::write(root.join("script.rs"), "pub fn authored() {}\n").unwrap();
    let (dirty, changed) = invocation(root);
    assert_eq!(supplied(&changed), dirty);
    assert_ne!(dirty, clean);
    assert_eq!(dirty.commit(), clean.commit());
    assert!(dirty.is_dirty());
    assert_eq!(supplied(&original), clean);
    assert!(capture::require_unchanged(root, &clean).is_err());

    git(root, &["add", "script.rs"]);
    git(root, &["commit", "-m", "authored input"]);
    let (committed, rebuilt) = invocation(root);
    assert_eq!(supplied(&rebuilt), committed);
    assert_ne!(committed.commit(), clean.commit());
    assert!(!committed.is_dirty());
    assert!(capture::require_unchanged(root, &dirty).is_err());
}
