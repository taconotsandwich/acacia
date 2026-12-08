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
    let (mut child, containment) = ProcessContainment::spawn(
        Command::new("sh")
            .args(["-c", "printf malformed"])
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
    let (startup_tx, startup_rx) = mpsc::sync_channel(1);
    let (finished_tx, finished_rx) = mpsc::channel();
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
        let _ = finished_tx.send(());
    });
    let startup = startup_rx.recv_timeout(Duration::from_secs(2));
    let stopped = finished_rx.recv_timeout(Duration::from_secs(1));
    // Release the sender even on regression, then join before reporting it.
    drop(commands_tx);
    drop(startup_rx);
    driver.join().unwrap();
    assert!(matches!(startup, Ok(Err(WorkerStartupError::ReadHello { .. }))));
    assert!(stopped.is_ok(), "failed handshake kept accepting commands");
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
