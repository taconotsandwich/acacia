use super::*;
use std::time::{Duration, Instant};

#[test]
fn cancellation_stops_a_running_compiler_and_its_child() {
    let directory = tempfile::tempdir().unwrap();
    let marker = directory.path().join("child");
    let mut command = Command::new("sh");
    command.env("ACACIA_CHILD_PID", &marker).args([
        "-c",
        "sleep 30 & printf '%s' $! > \"$ACACIA_CHILD_PID\"; wait",
    ]);
    let start = Instant::now();
    let failure = run_cancellable_cargo_build("fixture", command, &|| {
        marker.exists() || start.elapsed() > Duration::from_secs(5)
    })
    .unwrap_err();
    assert!(
        matches!(failure, NativePluginError::BuildCancelled { .. }),
        "{failure}"
    );
    assert!(marker.exists(), "compiler never started");
    let pid = std::fs::read_to_string(marker).unwrap();
    assert!(
        !Command::new("kill")
            .args(["-0", &pid])
            .output()
            .unwrap()
            .status
            .success(),
        "compiler child remains alive"
    );
}

#[test]
fn compiler_exit_cannot_leave_a_pipe_holding_descendant_running() {
    let mut command = Command::new("sh");
    command.args(["-c", "sleep 30 & printf compiler-finished"]);
    let measurement = acacia_benchmark_support::MeasurementTimer::start();
    let failure = run_cancellable_cargo_build("fixture", command, &|| false).unwrap_err();
    measurement.finish("project.compiler.pipe-holder-cleanup");
    let NativePluginError::BuildFailed { message, .. } = failure else {
        panic!("descendant cleanup must report the failed compiler lifecycle");
    };
    assert!(message.contains("cleanup-complete=true"), "{message}");
    assert!(message.contains("compiler-finished"), "{message}");
}

#[test]
fn failed_cleanup_is_never_reported_as_successful_cancellation() {
    let mut failure =
        acacia_process_supervisor::check_cancellation("fixture", None, &|| true).unwrap_err();
    failure.cleanup_complete = false;
    failure.stderr = b"cleanup failure details".to_vec();
    let NativePluginError::BuildFailed { message, .. } = process_failure("fixture", failure) else {
        panic!("lost incomplete cleanup diagnostics");
    };
    assert!(message.contains("cleanup-complete=false"));
    assert!(message.contains("cleanup failure details"));
}

#[test]
fn compiler_status_and_diagnostics_are_preserved() {
    let mut command = Command::new("sh");
    command.args(["-c", "printf progress; printf diagnostic >&2; exit 17"]);
    let output = run_cancellable_cargo_build("fixture", command, &|| false).unwrap();
    assert_eq!(output.status.code(), Some(17));
    assert_eq!(output.stdout, b"progress");
    assert_eq!(output.stderr, b"diagnostic");
}
