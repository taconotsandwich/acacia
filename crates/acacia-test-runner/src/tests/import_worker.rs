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

/// Runs `stage_import_worker` in a child of this test binary, with the fixture
/// worker path set to `source` or removed, and returns the child's stderr. Each
/// child stops before it writes beside the test executable.
#[cfg(feature = "build")]
fn staging_child_stderr(source: Option<&Path>) -> String {
    use std::{
        process::Command,
        time::{Duration, Instant},
    };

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
