use std::{
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

const TEST_ENV: &str = "ACACIA_PLAY_IMAGE_FIXTURE_TEST";
const STARTED_ENV: &str = "ACACIA_PLAY_IMAGE_FIXTURE_STARTED";

pub(super) fn run_in_subprocess() -> bool {
    run_in_subprocess_with(|_, _| {})
}

/// [`run_in_subprocess`] with the environment `configure` sets on the test
/// process, given a folder that lives as long as that process.
pub(super) fn run_in_subprocess_with(configure: impl FnOnce(&Path, &mut Command)) -> bool {
    let thread = std::thread::current();
    let name = thread.name().expect("the test runner names each test thread");
    if std::env::var(TEST_ENV).ok().as_deref() == Some(name) {
        let started = std::env::var_os(STARTED_ENV).expect("parent supplies the start marker");
        std::fs::write(started, name).unwrap();
        return false;
    }

    // Another test's fork can inherit a writable executable descriptor until
    // exec, even after this thread closes it. Write and publish in one test process.
    let directory = tempfile::tempdir().unwrap();
    let started = directory.path().join("started");
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args(["--exact", name, "--test-threads=1", "--nocapture"])
        .env(TEST_ENV, name)
        .env(STARTED_ENV, &started);
    configure(directory.path(), &mut command);
    let output = acacia_process_supervisor::run_captured(
        &mut command,
        "run isolated Play image fixture",
        Some(Instant::now() + Duration::from_secs(60)),
        &|| false,
        &[],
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
