use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use acacia_asset::{ImportTarget, ImporterCatalog};
use acacia_import_protocol::{
    read_worker_frame, read_worker_hello, write_coordinator_frame, CoordinatorFrame, SessionToken,
    WorkerFrame, WorkerInitialization,
};

use super::{ProcessRetirement, WorkerProcess, WorkerStartupError, WORKER_SESSION_TOKEN_ENV};

#[test]
fn worker_authenticates_as_a_distinct_process_and_shuts_down() {
    let token = SessionToken::new([11; 32]);
    let mut child = Command::new(fixture_worker_path())
        .env(WORKER_SESSION_TOKEN_ENV, token.to_hex())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let child_id = child.id();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = child.stdout.take().unwrap();

    let hello = read_worker_hello(&mut stdout).unwrap();
    hello.validate(&token, child_id).unwrap();
    assert_ne!(hello.pid, std::process::id());

    let initialization = initialization();
    write_coordinator_frame(
        &mut stdin,
        &CoordinatorFrame::Initialize(initialization.clone()),
    )
    .unwrap();
    let ready = match read_worker_frame(&mut stdout).unwrap() {
        WorkerFrame::Ready(ready) => ready,
        other => panic!("worker did not become ready: {other:?}"),
    };
    ready.validate_catalog_provenance(&initialization).unwrap();
    assert_eq!(
        ready.catalog(),
        &ImporterCatalog::new(ready.catalog().importers().to_vec()).unwrap()
    );

    write_coordinator_frame(&mut stdin, &CoordinatorFrame::Shutdown).unwrap();
    drop(stdin);
    assert!(child.wait().unwrap().success());
}

#[test]
fn invalid_explicit_worker_path_is_a_hard_startup_failure() {
    let project = tempfile::tempdir().unwrap();
    let missing = project.path().join("missing-import-worker");

    let failure = match WorkerProcess::start(
        &missing,
        &initialization(),
        Duration::from_secs(1),
        None,
        ProcessRetirement::new(|| {}),
    ) {
        Ok(_) => panic!("missing explicit worker must reject startup"),
        Err(failure) => failure,
    };

    assert!(matches!(
        failure,
        WorkerStartupError::InvalidExecutable { ref path, .. } if path == &missing
    ));
}

fn initialization() -> WorkerInitialization {
    WorkerInitialization::new(
        "test-engine",
        ImportTarget::default(),
        vec!["acacia-core".to_string()],
        Vec::new(),
    )
    .unwrap()
}

fn fixture_worker_path() -> PathBuf {
    let executable = std::env::var_os("ACACIA_IMPORT_FIXTURE_WORKER_PATH")
        .expect("ACACIA_IMPORT_FIXTURE_WORKER_PATH must name the exact fixture worker");
    Path::new(&executable).to_path_buf()
}
