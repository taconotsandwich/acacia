use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use acacia_asset::{
    ImportProgressUpdate, ImportTarget, ImportValidateSettingsRequest, ImporterCatalog,
    ImporterRequest, ImporterSettings,
};
use acacia_import_protocol::{
    read_worker_frame, read_worker_hello, write_coordinator_frame, write_worker_frame,
    CoordinatorFrame, SessionToken, WorkerFrame, WorkerInitialization,
};

use super::{
    invoke_protocol, InvocationError, InvocationEvent, ProcessRetirement, WorkerProcess,
    WorkerStartupError, WorkerTransportError, WORKER_SESSION_TOKEN_ENV,
};
use crate::test_support::fixture_worker_path;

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

#[test]
fn progress_for_another_request_is_a_protocol_violation_and_names_both_ids() {
    let mut worker_output = Vec::new();
    write_worker_frame(
        &mut worker_output,
        &WorkerFrame::Progress {
            request_id: 9,
            update: ImportProgressUpdate::new("working", 1, Some(2)).unwrap(),
        },
    )
    .unwrap();
    let mut coordinator_output = Vec::new();
    let mut next_request_id = 4;
    let request = ImporterRequest::ValidateSettings(ImportValidateSettingsRequest {
        settings: ImporterSettings::empty(),
    });
    let (events_tx, _events_rx) = mpsc::sync_channel::<InvocationEvent>(1);

    let error = invoke_protocol(
        &mut coordinator_output,
        &mut worker_output.as_slice(),
        &mut next_request_id,
        "image",
        &request,
        &ImportTarget::default(),
        &events_tx,
    )
    .unwrap_err();

    let InvocationError::Transport(WorkerTransportError::Protocol(message)) = error else {
        panic!("mismatched progress request id must be a protocol violation");
    };
    assert_eq!(
        message,
        "import worker reported progress for request 9 while request 4 was active"
    );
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
