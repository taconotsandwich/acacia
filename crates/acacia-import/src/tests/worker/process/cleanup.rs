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
    let error =
        reap_shared_process_until(&fixture.0, started + Duration::from_millis(40)).unwrap_err();
    assert!(error.contains("survived the cleanup deadline"));
    assert!(started.elapsed() < Duration::from_secs(1));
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
        let _ = wait.recv_timeout(Duration::from_secs(2));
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
    assert!(started.elapsed() < Duration::from_secs(1));
}
