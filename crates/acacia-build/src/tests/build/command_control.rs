use super::*;
use acacia_process_supervisor::ProcessRunErrorKind;
use std::{
    process::Command,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

fn context() -> (tempfile::TempDir, BuildContext) {
    let directory = tempfile::tempdir().unwrap();
    std::fs::write(
        directory.path().join("acacia.toml"),
        "[project]\nname = \"command-control\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    ).unwrap();
    let context = BuildContext::new(
        directory.path(),
        BuildProfile::Dev,
        TargetPlatform::detect_host(),
    )
    .unwrap();
    (directory, context)
}

#[test]
fn build_commands_capture_output_and_keep_compiler_servers_in_the_invocation() {
    let (_directory, context) = context();
    let output = context.run_command(
        Command::new("sh").args(["-c", "printf '%s/%s/%s' \"$DOTNET_CLI_USE_MSBUILD_SERVER\" \"$MSBUILDDISABLENODEREUSE\" \"$UseSharedCompilation\"; printf diagnostic >&2; exit 7"]),
        "compiler fixture",
    ).unwrap();
    assert_eq!(output.status.code(), Some(7));
    assert_eq!(output.stdout, b"0/1/false");
    assert_eq!(output.stderr, b"diagnostic");
}

#[test]
fn cancellation_during_a_build_command_retains_output_and_stops_its_child() {
    let (directory, mut context) = context();
    let canceled = Arc::new(AtomicBool::new(false));
    context.process_cancellation = Some(Arc::clone(&canceled));
    context.process_deadline = Some(Instant::now() + Duration::from_secs(15));
    let started = directory.path().join("started");
    let signal = started.clone();
    let cancel = std::thread::spawn(move || {
        let limit = Instant::now() + Duration::from_secs(5);
        while !signal.exists() && Instant::now() < limit {
            std::thread::sleep(Duration::from_millis(5));
        }
        canceled.store(true, Ordering::Release);
    });
    let result = context.run_command(
        Command::new("sh")
            .env("ACACIA_TEST_STARTED", &started)
            .args([
                "-c",
                "printf building; printf ready > \"$ACACIA_TEST_STARTED\"; sleep 30 & wait",
            ]),
        "running compiler fixture",
    );
    cancel.join().unwrap();
    assert!(
        started.exists(),
        "compiler fixture did not start: {result:?}"
    );
    let CliError::Process(failure) = result.unwrap_err() else {
        panic!("build command lost its structured process failure");
    };
    assert_eq!(failure.kind, ProcessRunErrorKind::Canceled);
    assert!(failure.cleanup_complete, "{failure}");
    assert_eq!(failure.stdout, b"building");
}

#[test]
fn successive_build_commands_share_one_absolute_deadline() {
    let (directory, mut context) = context();
    let deadline = Instant::now() + Duration::from_secs(3);
    context.process_deadline = Some(deadline);
    assert!(
        context
            .run_command(Command::new("true").arg("first step"), "first build step")
            .unwrap()
            .status
            .success()
    );
    std::thread::sleep(
        deadline.saturating_duration_since(Instant::now()) + Duration::from_millis(10),
    );
    let marker = directory.path().join("late-command");
    let failure = context
        .run_command(Command::new("touch").arg(&marker), "second build step")
        .unwrap_err();
    let CliError::Process(failure) = failure else {
        panic!("build command lost its expired deadline");
    };
    assert_eq!(failure.kind, ProcessRunErrorKind::Deadline);
    assert!(failure.cleanup_complete);
    assert!(!marker.exists());
}
