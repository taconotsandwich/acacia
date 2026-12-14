use std::fs::{self, OpenOptions};

use acacia_file_lock::FileLock;

use super::*;

#[test]
fn every_step_is_listed_once_in_order() {
    let names: Vec<String> = StartupStep::ALL
        .iter()
        .map(|step| serde_json::to_string(step).unwrap())
        .collect();
    assert_eq!(
        names,
        [
            "\"boot\"",
            "\"packages\"",
            "\"project\"",
            "\"import\"",
            "\"world\"",
            "\"renderers\"",
            "\"extensions\"",
            "\"layout\"",
            "\"window\""
        ]
    );
}

#[test]
fn the_files_are_named_in_the_startup_directory() {
    let files = StartupFiles::in_dir("/state/startup");
    assert_eq!(files.dir(), Path::new("/state/startup"));
    assert_eq!(files.current(), Path::new("/state/startup/current.json"));
    assert_eq!(files.last(), Path::new("/state/startup/last.json"));
    assert_eq!(files.lock(), Path::new("/state/startup/editor.lock"));
}

/// A lock is per open file, so this process holding it stands in for an
/// editor holding it.
#[test]
fn an_editor_runs_while_it_holds_the_lock() {
    let directory = tempfile::tempdir().unwrap();
    let files = StartupFiles::in_dir(directory.path());
    assert!(!files.editor_running().unwrap());

    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(files.lock())
        .unwrap();
    let held = FileLock::lock(file).unwrap();
    assert!(files.editor_running().unwrap());
    // The probe leaves the lock as it found it.
    assert!(files.editor_running().unwrap());
    drop(held);
    assert!(!files.editor_running().unwrap());
}

#[test]
fn a_missing_snapshot_is_none_and_one_that_is_not_a_snapshot_is_an_error() {
    let directory = tempfile::tempdir().unwrap();
    let files = StartupFiles::in_dir(directory.path());
    assert!(files.read_current().unwrap().is_none());
    assert!(files.read_last().unwrap().is_none());

    fs::write(files.current(), "{\"at_ms\":1,\"kind\":\"ready\"}\n").unwrap();
    assert!(matches!(files.read_current(), Err(SnapshotError::Parse(_))));
    fs::create_dir(files.last()).unwrap();
    assert!(matches!(files.read_last(), Err(SnapshotError::Io(_))));
}

#[test]
fn unix_now_ms_returns_current_epoch_milliseconds() {
    let expected = u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis()).unwrap();
    let actual = unix_now_ms();
    assert!(actual > 0, "unix_now_ms must be positive");
    assert!(
        actual.abs_diff(expected) < 60_000,
        "actual={actual}, expected={expected}"
    );
}
