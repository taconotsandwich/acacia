use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    string::String,
    time::{Duration, SystemTime},
    vec,
    vec::Vec,
};

use crate::{ENGINE_IDENTITY_FILE, EngineBuildIdentity, capture};

fn git(root: &Path, args: &[&str]) -> String {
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
    String::from_utf8(output.stdout).unwrap().trim().into()
}

fn repository() -> tempfile::TempDir {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    git(root, &["init", "--ref-format=files"]);
    git(root, &["config", "user.name", "Engine identity test"]);
    git(root, &["config", "user.email", "identity@example.invalid"]);
    git(root, &["config", "commit.gpgsign", "false"]);
    git(root, &["config", "core.logAllRefUpdates", "true"]);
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

/// Git prints resolved paths, and a temporary folder may sit behind a symlink.
fn git_dir(root: &Path) -> PathBuf {
    root.canonicalize().unwrap().join(".git")
}

fn sorted(mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths.sort();
    paths
}

/// The rerun inputs of the repository at `root`, each in its canonical form and
/// in the order `rerun_inputs` gives them. git names them by absolute paths with
/// forward slashes, which on Windows differ in form from the canonical fixture
/// paths they are compared with.
fn canonical_rerun_inputs(root: &Path) -> Vec<PathBuf> {
    capture::rerun_inputs(root)
        .unwrap()
        .iter()
        .map(|input| input.canonicalize().unwrap())
        .collect()
}

#[test]
fn captures_clean_staged_and_unstaged_engine_changes_but_not_untracked_files() {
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
    assert_eq!(capture::from_source(root).unwrap(), clean);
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
        &["worktree", "add", "-b", "engine-test", tree.to_str().unwrap()],
    );
    git(&tree, &["commit", "--allow-empty", "-m", "worktree"]);
    let identity = capture::from_source(&tree).unwrap();
    assert_eq!(identity.commit(), git(&tree, &["rev-parse", "HEAD"]));
    assert_ne!(identity.commit(), capture::from_source(repo.path()).unwrap().commit());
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

    // Only a tracked change makes the source dirty.
    fs::write(root.join("script.rs"), "pub fn authored() {}\n").unwrap();
    git(root, &["add", "script.rs"]);
    let (dirty, changed) = invocation(root);
    assert_eq!(supplied(&changed), dirty);
    assert_ne!(dirty, clean);
    assert_eq!(dirty.commit(), clean.commit());
    assert!(dirty.is_dirty());
    assert_eq!(supplied(&original), clean);
    assert!(capture::require_unchanged(root, &clean).is_err());

    git(root, &["commit", "-m", "authored input"]);
    let (committed, rebuilt) = invocation(root);
    assert_eq!(supplied(&rebuilt), committed);
    assert_ne!(committed.commit(), clean.commit());
    assert!(!committed.is_dirty());
    assert!(capture::require_unchanged(root, &dirty).is_err());
}

#[test]
fn rerun_inputs_are_head_the_index_its_reflog_and_the_branch_ref() {
    let repository = repository();
    let root = repository.path();
    let dir = git_dir(root);
    let branch = dir.join(git(root, &["symbolic-ref", "HEAD"]));
    let inputs = canonical_rerun_inputs(root);
    assert_eq!(
        inputs,
        sorted(vec![dir.join("HEAD"), dir.join("index"), dir.join("logs/HEAD"), branch,])
    );
    assert!(inputs.iter().all(|input| input.exists()));
}

#[test]
fn rerun_inputs_follow_a_branch_ref_into_packed_refs() {
    let repository = repository();
    let root = repository.path();
    let dir = git_dir(root);
    let branch = dir.join(git(root, &["symbolic-ref", "HEAD"]));
    git(root, &["pack-refs", "--all"]);
    assert!(!branch.exists());
    assert_eq!(
        canonical_rerun_inputs(root),
        sorted(vec![
            dir.join("HEAD"),
            dir.join("index"),
            dir.join("logs/HEAD"),
            dir.join("packed-refs"),
        ])
    );
}

#[test]
fn detached_head_watches_no_branch_ref() {
    let repository = repository();
    let root = repository.path();
    let dir = git_dir(root);
    let branch = dir.join(git(root, &["symbolic-ref", "HEAD"]));
    git(root, &["checkout", "--detach"]);
    assert!(branch.exists());
    assert_eq!(
        canonical_rerun_inputs(root),
        sorted(vec![dir.join("HEAD"), dir.join("index"), dir.join("logs/HEAD")])
    );
}

#[test]
fn worktree_watches_its_own_head_and_index_and_the_shared_branch_ref() {
    let repo = repository();
    let parent = tempfile::tempdir().unwrap();
    let tree = parent.path().join("engine");
    git(
        repo.path(),
        &["worktree", "add", "-b", "engine-test", tree.to_str().unwrap()],
    );
    git(&tree, &["commit", "--allow-empty", "-m", "worktree"]);
    let common = git_dir(repo.path());
    let own = common.join("worktrees/engine");
    assert_eq!(
        canonical_rerun_inputs(&tree),
        sorted(vec![
            own.join("HEAD"),
            own.join("index"),
            own.join("logs/HEAD"),
            common.join("refs/heads/engine-test"),
        ])
    );
}

#[test]
fn exported_source_reruns_only_for_its_stamp() {
    let export = tempfile::tempdir().unwrap();
    assert_eq!(
        capture::rerun_inputs(export.path()).unwrap(),
        vec![export.path().join(ENGINE_IDENTITY_FILE)]
    );
}

#[test]
fn source_capture_leaves_the_index_untouched() {
    let repository = repository();
    let root = repository.path();
    let index = root.join(".git/index");
    let before = fs::read(&index).unwrap();
    fs::File::options()
        .write(true)
        .open(root.join(".gitignore"))
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(24 * 60 * 60))
        .unwrap();
    assert!(!capture::from_source(root).unwrap().is_dirty());
    assert!(fs::read(&index).unwrap() == before, "capture rewrote the index");
    // A plain status refreshes the stale entry, so the check above can fail.
    git(root, &["status"]);
    assert!(fs::read(&index).unwrap() != before, "status kept the index");
}

#[test]
fn non_zero_git_exit_reports_status_and_stderr() {
    let broken = tempfile::tempdir().unwrap();
    fs::write(broken.path().join(".git"), "gitdir: missing\n").unwrap();
    let result = capture::from_source(broken.path());
    let Err(capture::CaptureError::GitNonZeroExit { status, stderr }) = result else {
        panic!("expected GitNonZeroExit, got {result:?}");
    };
    assert!(!status.success());
    assert!(!stderr.is_empty());
}
