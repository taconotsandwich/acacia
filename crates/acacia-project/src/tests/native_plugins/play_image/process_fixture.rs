use std::{
    process::Command,
    time::{Duration, Instant},
};

const TEST_ENV: &str = "ACACIA_PLAY_IMAGE_FIXTURE_TEST";
const STARTED_ENV: &str = "ACACIA_PLAY_IMAGE_FIXTURE_STARTED";

pub(super) fn run_in_subprocess() -> bool {
    let thread = std::thread::current();
    let name = thread
        .name()
        .expect("the test runner names each test thread");
    if std::env::var(TEST_ENV).ok().as_deref() == Some(name) {
        let started = std::env::var_os(STARTED_ENV).expect("parent supplies the start marker");
        std::fs::write(started, name).unwrap();
        return false;
    }

    // Another test's fork can inherit a writable executable descriptor until
    // exec, even after this thread closes it. Write and publish in one test process.
    let directory = tempfile::tempdir().unwrap();
    let started = directory.path().join("started");
    let output = acacia_process_supervisor::run_captured(
        Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--test-threads=1", "--nocapture"])
            .env(TEST_ENV, name)
            .env(STARTED_ENV, &started),
        "run isolated Play image fixture",
        Some(Instant::now() + Duration::from_secs(60)),
        &|| false,
    )
    .unwrap();
    assert!(
        output.status.success(),
        "{name}: {}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        std::fs::read_to_string(started).expect("the selected test must have run"),
        name
    );
    true
}
