use acacia_asset::{ImportValidateSettingsRequest, ImporterSettings};

use super::*;

struct Fixture(SharedProcess);

impl Fixture {
    fn spawn() -> Self {
        let (child, containment) =
            ProcessContainment::spawn(Command::new("sh").args(["-c", "sleep 30 & wait"])).unwrap();
        Self(Arc::new(Mutex::new(ProcessState {
            child,
            containment,
            termination_requested: false,
            termination_error: None,
        })))
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        terminate_shared_process(&self.0);
        reap_shared_process_until(&self.0, Instant::now() + CLEANUP_TIMEOUT).unwrap();
    }
}

#[test]
fn worker_cleanup_wait_has_a_deadline_and_retains_the_outcome() {
    let fixture = Fixture::spawn();
    let started = Instant::now();
    let error = reap_shared_process_until(&fixture.0, started + Duration::from_millis(40)).unwrap_err();
    assert!(error.contains("survived the cleanup deadline"));
    assert!(started.elapsed() < Duration::from_secs(5));
    terminate_shared_process(&fixture.0);
    let retirement = ProcessRetirement::new(|| {});
    retirement.defer();
    finish_reaping(
        &fixture.0,
        ReapCommand {
            driver: None,
            retirement: retirement.clone(),
        },
        Instant::now() + CLEANUP_TIMEOUT,
    );
    retirement.wait_until(Instant::now()).unwrap();
    assert!(fixture.0.lock().unwrap().containment.is_empty().unwrap());
}

#[test]
fn worker_cleanup_does_not_join_a_driver_that_keeps_waiting() {
    let fixture = Fixture::spawn();
    terminate_shared_process(&fixture.0);
    reap_shared_process_until(&fixture.0, Instant::now() + CLEANUP_TIMEOUT).unwrap();
    let (release, wait) = mpsc::channel();
    let (finished, completion) = mpsc::channel();
    let driver = std::thread::spawn(move || {
        let _ = wait.recv_timeout(Duration::from_secs(30));
        let _ = finished.send(());
    });
    let retirement = ProcessRetirement::new(|| {});
    retirement.defer();
    let started = Instant::now();
    finish_reaping(
        &fixture.0,
        ReapCommand {
            driver: Some(driver),
            retirement: retirement.clone(),
        },
        started + Duration::from_millis(40),
    );
    release.send(()).unwrap();
    completion.recv_timeout(Duration::from_secs(2)).unwrap();
    let error = retirement.wait_until(Instant::now()).unwrap_err();
    assert!(error.contains("retained a pipe"));
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn failed_handshake_stops_driver_while_the_command_sender_remains_open() {
    // Keep stdin open until the driver drops it so `write_shared_session_token`
    // does not race with child exit (`BrokenPipe`) before `read_worker_hello`.
    let (mut child, containment) = ProcessContainment::spawn(
        Command::new("sh")
            .args(["-c", "printf malformed; cat >/dev/null"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped()),
    )
    .unwrap();
    let process_id = child.id();
    let stdin = Arc::new(Mutex::new(child.stdin.take().unwrap()));
    let stdout = child.stdout.take().unwrap();
    let _fixture = Fixture(Arc::new(Mutex::new(ProcessState {
        child,
        containment,
        termination_requested: false,
        termination_error: None,
    })));
    let (commands_tx, commands_rx) = mpsc::channel();
    let (startup_tx, startup_rx) = mpsc::sync_channel(0);
    let driver = std::thread::spawn(move || {
        run_driver(
            stdin,
            stdout,
            commands_rx,
            startup_tx,
            PathBuf::from("malformed-worker"),
            process_id,
            SessionToken::new([1; 32]),
            WorkerInitialization::new(
                "test-engine",
                ImportTarget::default(),
                vec!["acacia-core".into()],
                Vec::new(),
            )
            .unwrap(),
            "test-worker".into(),
        );
    });
    let startup = startup_rx.recv();
    let (reply_tx, reply_rx) = mpsc::sync_channel(1);
    drop(reply_rx);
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
    if accepted_command {
        drop(commands_tx);
    }
    driver.join().unwrap();
    assert!(
        matches!(startup, Ok(Err(WorkerStartupError::ReadHello { .. }))),
        "unexpected startup result: {startup:?}"
    );
    assert!(!accepted_command, "failed handshake kept accepting commands");
}

#[test]
fn terminate_child_stops_spawned_process_and_empties_containment() {
    let mut command = Command::new("sh");
    command.args(["-c", "sleep 30"]);
    let (mut child, containment) = ProcessContainment::spawn(&mut command).expect("spawn contained process");

    terminate_child(&mut child, &containment);

    assert!(child.try_wait().expect("poll terminated child").is_some());
    assert!(containment.is_empty().expect("check containment after termination"));
}

#[test]
fn unacknowledged_shutdown_terminates_immediately_without_waiting_for_deadline() {
    let (mut child, containment) =
        ProcessContainment::spawn(Command::new("sh").args(["-c", "sleep 30"]).stdin(Stdio::piped())).unwrap();
    let stdin = child.stdin.take().unwrap();
    let process = Arc::new(Mutex::new(ProcessState {
        child,
        containment,
        termination_requested: false,
        termination_error: None,
    }));
    let reaper = start_reaper(Arc::clone(&process)).unwrap();
    let (commands_tx, commands_rx) = mpsc::channel::<DriverCommand>();
    let driver = std::thread::spawn(move || {
        if let Ok(DriverCommand::Shutdown { reply }) = commands_rx.recv() {
            drop(reply);
        }
    });
    let retirement = ProcessRetirement::new(|| {});
    let worker = WorkerProcess {
        control: ImportPreparationControl::default(),
        process: Arc::clone(&process),
        stdin: Arc::new(Mutex::new(stdin)),
        commands: Some(commands_tx),
        driver: Some(driver),
        reaper: Some(reaper),
        retirement: Some(retirement.clone()),
        cleanup_handed_off: false,
    };

    let deadline = Instant::now() + Duration::from_secs(2);
    worker.shutdown_until(deadline);
    assert!(
        Instant::now() < deadline,
        "unacknowledged shutdown must terminate immediately instead of waiting for the deadline"
    );
    retirement.wait_until(Instant::now() + CLEANUP_TIMEOUT).unwrap();
}

#[test]
fn reap_shared_process_until_waits_for_live_descendant_after_root_exit() {
    let (mut child, containment) = ProcessContainment::spawn(
        Command::new("sh")
            .args(["-c", "sleep 30 >/dev/null 2>&1 &"])
            .stdout(Stdio::piped()),
    )
    .unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let fixture = Fixture(Arc::new(Mutex::new(ProcessState {
        child,
        containment,
        termination_requested: false,
        termination_error: None,
    })));
    std::io::Read::read_to_end(&mut stdout, &mut Vec::new()).unwrap();

    let error = reap_shared_process_until(&fixture.0, Instant::now() + Duration::from_millis(200))
        .expect_err("reap_shared_process_until must fail while a descendant survives root exit");
    assert!(error.contains("survived the cleanup deadline"), "{error}");
    assert!(!fixture.0.lock().unwrap().containment.is_empty().unwrap());
}
