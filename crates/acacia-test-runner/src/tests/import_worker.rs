use std::{
    sync::Barrier,
    thread,
    time::{Duration, SystemTime},
};

use super::*;

#[test]
fn staging_onto_own_path_leaves_bytes_unchanged() {
    let directory = tempfile::tempdir().unwrap();
    let worker = directory.path().join("acacia-import-worker");
    let expected = b"import-worker-binary-bytes";
    fs::write(&worker, expected).unwrap();

    stage_import_worker_to(&worker, &worker);
    assert_eq!(fs::read(&worker).unwrap(), expected);

    let alias = directory.path().join("./acacia-import-worker");
    stage_import_worker_to(&worker, &alias);
    assert_eq!(fs::read(&worker).unwrap(), expected);
}

#[test]
fn staging_to_different_path_copies_bytes() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source-worker");
    let destination = directory.path().join("staged-worker");
    let expected = b"new-import-worker-bytes";
    fs::write(&source, expected).unwrap();

    stage_import_worker_to(&source, &destination);
    assert_eq!(fs::read(&destination).unwrap(), expected);

    let updated = b"updated-import-worker-bytes";
    fs::write(&source, updated).unwrap();
    stage_import_worker_to(&source, &destination);
    assert_eq!(fs::read(&destination).unwrap(), updated);
}

#[test]
fn staging_the_same_bytes_again_keeps_the_staged_file() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source-worker");
    let destination = directory.path().join("staged-worker");
    fs::write(&source, b"import-worker-bytes").unwrap();
    stage_import_worker_to(&source, &destination);
    let staged_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
    fs::File::options()
        .write(true)
        .open(&destination)
        .unwrap()
        .set_modified(staged_at)
        .unwrap();

    stage_import_worker_to(&source, &destination);

    assert_eq!(fs::metadata(&destination).unwrap().modified().unwrap(), staged_at);
}

#[test]
fn callers_staging_together_all_find_the_one_file_the_first_staged() {
    const CALLERS: usize = 8;
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source-worker");
    let destination = directory.path().join("staged-worker");
    fs::write(&source, vec![7; 1 << 20]).unwrap();
    let start = Barrier::new(CALLERS);

    let found: Vec<_> = thread::scope(|scope| {
        let callers: Vec<_> = (0..CALLERS)
            .map(|_| {
                scope.spawn(|| {
                    start.wait();
                    stage_import_worker_to(&source, &destination);
                    fs::metadata(&destination).unwrap().modified().unwrap()
                })
            })
            .collect();
        callers.into_iter().map(|caller| caller.join().unwrap()).collect()
    });

    assert_eq!(found, vec![found[0]; CALLERS]);
}

#[cfg(unix)]
#[test]
fn a_staged_worker_can_be_run() {
    use std::os::unix::fs::PermissionsExt;

    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("source-worker");
    let destination = directory.path().join("staged-worker");
    fs::write(&source, b"import-worker-bytes").unwrap();

    stage_import_worker_to(&source, &destination);

    assert_eq!(fs::metadata(&destination).unwrap().permissions().mode() & 0o777, 0o755);
}

/// Runs `stage_import_worker` in a child of this test binary, with the fixture
/// worker path set to `source` or removed, and returns the child's stderr. Each
/// child stops before it writes beside the test executable.
#[cfg(feature = "build")]
fn staging_child_stderr(source: Option<&Path>) -> String {
    use std::{process::Command, time::Instant};

    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args([
        "--exact",
        "import_worker::tests::stage_import_worker_child",
        "--ignored",
        "--nocapture",
    ]);
    match source {
        Some(source) => command.env("ACACIA_IMPORT_FIXTURE_WORKER_PATH", source),
        None => command.env_remove("ACACIA_IMPORT_FIXTURE_WORKER_PATH"),
    };
    let output = acacia_process_supervisor::run_captured(
        &mut command,
        "stage import worker child",
        Some(Instant::now() + Duration::from_secs(20)),
        &|| false,
        &[],
    )
    .unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(
        !output.status.success(),
        "staging returned without a worker to stage:\n{}\n{stderr}",
        String::from_utf8_lossy(&output.stdout)
    );
    stderr
}

#[cfg(feature = "build")]
#[test]
fn staging_reads_the_fixture_worker_path_and_copies_from_it() {
    let stderr = staging_child_stderr(None);
    assert!(
        stderr.contains("ACACIA_IMPORT_FIXTURE_WORKER_PATH must name the fixture import worker"),
        "{stderr}"
    );

    let directory = tempfile::tempdir().unwrap();
    let missing = directory.path().join("missing-import-worker");
    let stderr = staging_child_stderr(Some(&missing));
    assert!(
        stderr.contains(&format!("stage import worker {}", missing.display())),
        "{stderr}"
    );
}

#[cfg(feature = "build")]
#[test]
#[ignore = "private subprocess entry; invoked with the fixture worker path set or removed"]
fn stage_import_worker_child() {
    stage_import_worker();
}
