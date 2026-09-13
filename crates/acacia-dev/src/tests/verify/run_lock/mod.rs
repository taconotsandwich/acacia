use super::{lock_busy_message, lock_path, VerifyRunLock, LOCK_FILE_NAME};
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const HELPER_MODE_ENV: &str = "ACACIA_TEST_VERIFY_RUN_LOCK_MODE";
const HELPER_ROOT_ENV: &str = "ACACIA_TEST_VERIFY_RUN_LOCK_ROOT";

#[test]
fn second_acquire_while_held_reports_the_busy_message() {
    let root = git_workspace();
    let path = lock_path(root.path()).unwrap();
    let first = VerifyRunLock::acquire(root.path()).unwrap();
    let error = VerifyRunLock::acquire(root.path())
        .err()
        .expect("a concurrent verifier must not acquire the workspace lock");
    assert_eq!(error, lock_busy_message(&path));

    drop(first);
}

#[test]
fn acquire_succeeds_again_after_release() {
    let root = git_workspace();
    let first = VerifyRunLock::acquire(root.path()).unwrap();
    let duplicate = first.file.as_ref().unwrap().try_clone().unwrap();

    drop(first);
    VerifyRunLock::acquire(root.path()).unwrap();
    drop(duplicate);
}

#[test]
fn remaining_lock_file_does_not_block_a_fresh_acquire() {
    let root = git_workspace();
    let path = lock_path(root.path()).unwrap();
    let first = VerifyRunLock::acquire(root.path()).unwrap();

    drop(first);
    assert!(path.is_file());
    VerifyRunLock::acquire(root.path()).unwrap();
}

#[test]
fn cross_process_contention_reaches_the_os_lock_and_drop_releases_it() {
    if run_child_mode() {
        return;
    }

    let root = git_workspace();
    let first = VerifyRunLock::acquire(root.path()).unwrap();
    run_helper(
            root.path(),
            "contended",
            "verify::run_lock::tests::cross_process_contention_reaches_the_os_lock_and_drop_releases_it",
        );
    drop(first);
    run_helper(
            root.path(),
            "released",
            "verify::run_lock::tests::cross_process_contention_reaches_the_os_lock_and_drop_releases_it",
        );
}

#[test]
fn deleting_target_cannot_bypass_cross_process_exclusion() {
    if run_child_mode() {
        return;
    }

    let root = git_workspace();
    std::fs::create_dir_all(root.path().join("target/acacia-dev")).unwrap();
    let first = VerifyRunLock::acquire(root.path()).unwrap();
    std::fs::remove_dir_all(root.path().join("target")).unwrap();
    run_helper(
        root.path(),
        "contended",
        "verify::run_lock::tests::deleting_target_cannot_bypass_cross_process_exclusion",
    );
    drop(first);
    run_helper(
        root.path(),
        "released",
        "verify::run_lock::tests::deleting_target_cannot_bypass_cross_process_exclusion",
    );
}

#[test]
fn linked_worktree_file_resolves_its_actual_git_admin_directory() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("linked");
    let admin = temp.path().join("repo/.git/worktrees/linked");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&admin).unwrap();
    std::fs::write(root.join(".git"), "gitdir: ../repo/.git/worktrees/linked\n").unwrap();

    assert_eq!(
        lock_path(&root).unwrap(),
        std::fs::canonicalize(admin).unwrap().join(LOCK_FILE_NAME)
    );
}

fn git_workspace() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join(".git")).unwrap();
    root
}

fn run_child_mode() -> bool {
    let Ok(mode) = std::env::var(HELPER_MODE_ENV) else {
        return false;
    };
    let root = std::env::var_os(HELPER_ROOT_ENV)
        .map(PathBuf::from)
        .expect("run-lock helper root");
    match mode.as_str() {
        "contended" => {
            let error = VerifyRunLock::acquire(&root)
                .err()
                .expect("another process holds the verifier lock");
            assert!(error.contains("already using this workspace"), "{error}");
        }
        "released" => {
            VerifyRunLock::acquire(&root)
                .expect("the OS lock must become available after owner drop");
        }
        _ => panic!("unknown run-lock helper mode {mode:?}"),
    }
    true
}

fn run_helper(root: &Path, mode: &str, test_name: &str) {
    let status = Command::new(std::env::current_exe().expect("current test executable"))
        .args(["--exact", test_name, "--nocapture"])
        .env(HELPER_MODE_ENV, mode)
        .env(HELPER_ROOT_ENV, root)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("start run-lock helper process");
    assert!(status.success(), "run-lock helper mode {mode:?} failed");
}
