use std::io::Cursor;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use acacia_asset::{
    AssetKey, ImportActionIdentity, ImportPrimaryInput, ImportProgressUpdate, ImportTarget,
    ImportValidateSettingsRequest, ImporterActionIdentity, ImporterCatalog, ImporterImplementation, ImporterRequest,
    ImporterSettings, hash_file,
};
use acacia_import_protocol::{
    CoordinatorFrame, ImporterInvocation, SessionToken, WorkerFrame, WorkerHello, WorkerInitialization, WorkerReady,
    read_worker_frame, read_worker_hello, write_coordinator_frame, write_session_token, write_worker_frame,
    write_worker_hello,
};

use super::{
    DriverCommand, InvocationError, InvocationEvent, ProcessRetirement, WorkerProcess, WorkerStartupError,
    WorkerTransportError, invoke_protocol, run_driver,
};
use crate::test_support::fixture_worker_path;

mod startup;

#[test]
fn worker_authenticates_as_a_distinct_process_and_shuts_down() {
    let initialization = initialization();
    let (mut child, mut stdin, _stdout) = ready_worker(&initialization);
    assert_ne!(child.id(), std::process::id());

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
        &crate::ImportPreparationControl::default(),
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
    let coordinator_output = Mutex::new(Vec::new());
    let mut next_request_id = 4;
    let request = ImporterRequest::ValidateSettings(ImportValidateSettingsRequest {
        settings: ImporterSettings::empty(),
    });
    let (events_tx, _events_rx) = mpsc::sync_channel::<InvocationEvent>(1);

    let error = invoke_protocol(
        &coordinator_output,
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

#[test]
fn a_cancel_for_an_inactive_request_is_a_protocol_violation_naming_both_ids() {
    let project = tempfile::tempdir().unwrap();
    let source = project.path().join("cancel.supervisor");
    std::fs::write(&source, b"cancel").unwrap();
    let request = cancellation_request(project.path(), &source);
    let initialization = supervisor_initialization();
    let (mut child, mut stdin, mut stdout) = ready_worker(&initialization);
    let invocation = ImporterInvocation::new(4, "test-supervisor-probe", ImporterRequest::Execute(request)).unwrap();

    write_coordinator_frame(&mut stdin, &CoordinatorFrame::Invoke(Box::new(invocation))).unwrap();
    wait_for_path(&source.with_extension("entered"));
    write_coordinator_frame(&mut stdin, &CoordinatorFrame::Cancel { request_id: 9 }).unwrap();

    let WorkerFrame::Fatal(fatal) = read_worker_frame(&mut stdout).unwrap() else {
        panic!("inactive cancellation must terminate the protocol session");
    };
    assert!(fatal.message.contains("request 9"), "{}", fatal.message);
    assert!(fatal.message.contains("request 4"), "{}", fatal.message);
    drop(stdin);
    assert!(!child.wait().unwrap().success());
}

#[test]
fn a_cancel_after_completion_is_ignored_and_the_completion_is_unchanged() {
    let initialization = initialization();
    let (mut child, mut stdin, mut stdout) = ready_worker(&initialization);
    let request = ImporterRequest::ValidateSettings(ImportValidateSettingsRequest {
        settings: ImporterSettings::empty(),
    });
    let first = ImporterInvocation::new(4, "copy", request.clone()).unwrap();

    write_coordinator_frame(&mut stdin, &CoordinatorFrame::Invoke(Box::new(first))).unwrap();
    let WorkerFrame::Completed(first_completion) = read_worker_frame(&mut stdout).unwrap() else {
        panic!("first invocation did not complete");
    };

    write_coordinator_frame(&mut stdin, &CoordinatorFrame::Cancel { request_id: 4 }).unwrap();
    let second = ImporterInvocation::new(5, "copy", request).unwrap();
    write_coordinator_frame(&mut stdin, &CoordinatorFrame::Invoke(Box::new(second))).unwrap();
    let WorkerFrame::Completed(second_completion) = read_worker_frame(&mut stdout).unwrap() else {
        panic!("late cancellation changed the next response");
    };

    assert_eq!(first_completion.request_id, 4);
    assert_eq!(second_completion.request_id, 5);
    assert_eq!(second_completion.outcome, first_completion.outcome);
    write_coordinator_frame(&mut stdin, &CoordinatorFrame::Shutdown).unwrap();
    drop(stdin);
    assert!(child.wait().unwrap().success());
}

#[test]
fn worker_reads_its_session_token_from_stdin_before_the_hello() {
    let mut child = Command::new(fixture_worker_path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    // No token frame: the worker must not say hello, and must fail.
    drop(child.stdin.take());
    let mut stdout = child.stdout.take().unwrap();
    assert!(read_worker_hello(&mut stdout).is_err());
    assert!(!child.wait().unwrap().success());

    let token = SessionToken::new([23; 32]);
    let mut child = Command::new(fixture_worker_path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let child_id = child.id();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = child.stdout.take().unwrap();
    write_session_token(&mut stdin, &token).unwrap();
    read_worker_hello(&mut stdout)
        .unwrap()
        .validate(&token, child_id)
        .unwrap();
    drop(stdin);
    assert!(!child.wait().unwrap().success());
}

#[test]
fn dropped_startup_receiver_stops_driver_while_the_command_sender_remains_open() {
    let token = SessionToken::new([1; 32]);
    let process_id = 42;
    let build_identity = "test-worker";
    let initialization = initialization();
    let mut worker_output = Vec::new();
    write_worker_hello(&mut worker_output, &WorkerHello::new(token.clone(), process_id)).unwrap();
    let ready = WorkerReady::new(ImporterCatalog::new(Vec::new()).unwrap(), build_identity).unwrap();
    write_worker_frame(&mut worker_output, &WorkerFrame::Ready(ready)).unwrap();
    let stdin = Arc::new(Mutex::new(Vec::new()));
    let stdout = Cursor::new(worker_output);
    let (commands_tx, commands_rx) = mpsc::channel();
    let (startup_tx, startup_rx) = mpsc::sync_channel(1);
    drop(startup_rx);
    let driver = std::thread::spawn(move || {
        run_driver(
            stdin,
            stdout,
            commands_rx,
            startup_tx,
            PathBuf::from("ready-worker"),
            process_id,
            token,
            initialization,
            build_identity.into(),
        );
    });
    let (reply_tx, reply_rx) = mpsc::sync_channel(1);
    drop(reply_rx);
    driver.join().unwrap();
    let accepted_command = commands_tx
        .send(DriverCommand::Invoke {
            importer_id: "test-importer".into(),
            request: Box::new(ImporterRequest::ValidateSettings(ImportValidateSettingsRequest {
                settings: ImporterSettings::empty(),
            })),
            target: ImportTarget::default(),
            reply: reply_tx,
        })
        .is_ok();
    assert!(!accepted_command, "dropped startup receiver kept accepting commands");
}

fn ready_worker(initialization: &WorkerInitialization) -> (Child, ChildStdin, ChildStdout) {
    let token = SessionToken::new([11; 32]);
    let mut child = Command::new(fixture_worker_path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    let child_id = child.id();
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = child.stdout.take().unwrap();

    write_session_token(&mut stdin, &token).unwrap();

    let hello = read_worker_hello(&mut stdout).unwrap();
    hello.validate(&token, child_id).unwrap();
    write_coordinator_frame(
        &mut stdin,
        &CoordinatorFrame::Initialize(Box::new(initialization.clone())),
    )
    .unwrap();
    let ready = match read_worker_frame(&mut stdout).unwrap() {
        WorkerFrame::Ready(ready) => ready,
        other => panic!("worker did not become ready: {other:?}"),
    };
    ready.validate_catalog_provenance(initialization).unwrap();
    assert_eq!(
        ready.catalog(),
        &ImporterCatalog::new(ready.catalog().importers().to_vec()).unwrap()
    );
    (child, stdin, stdout)
}

fn supervisor_initialization() -> WorkerInitialization {
    WorkerInitialization::new(
        "test-engine",
        ImportTarget::default(),
        vec![
            "acacia-core".to_string(),
            crate::worker::test_importers::PACKAGE_SUPERVISOR_PROBE.to_string(),
        ],
        Vec::new(),
    )
    .unwrap()
}

fn cancellation_request(project: &std::path::Path, source: &std::path::Path) -> acacia_asset::ImportExecuteRequest {
    let asset_id = acacia_core::AssetId::new();
    let primary = ImportPrimaryInput::new(
        asset_id,
        AssetKey::project("cancel.supervisor").unwrap(),
        hash_file(source).unwrap(),
    )
    .unwrap();
    let importer = ImporterActionIdentity::new(
        "test-supervisor-probe",
        "v1",
        "cancel-when-requested",
        crate::worker::test_importers::PACKAGE_SUPERVISOR_PROBE,
        "test-engine",
        ImporterImplementation::BuiltIn,
    )
    .unwrap();
    let identity = ImportActionIdentity::new(
        primary,
        Vec::new(),
        Vec::new(),
        ImporterSettings::empty(),
        ImportTarget::default(),
        importer,
    )
    .unwrap();
    acacia_asset::ImportExecuteRequest::new(
        identity,
        source.to_string_lossy(),
        project.join("cache").to_string_lossy(),
        project.to_string_lossy(),
    )
    .unwrap()
}

fn wait_for_path(path: &std::path::Path) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !path.exists() {
        assert!(Instant::now() < deadline, "path did not appear: {}", path.display());
        std::thread::sleep(Duration::from_millis(10));
    }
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
