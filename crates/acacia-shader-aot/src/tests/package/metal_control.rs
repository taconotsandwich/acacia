use super::*;
use acacia_process_supervisor::{ProcessRunError, ProcessRunErrorKind};
use std::{
    os::unix::fs::PermissionsExt,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

fn tool(directory: &Path, body: &str) -> PathBuf {
    let executable = directory.join("fixture-xcrun");
    std::fs::write(&executable, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755)).unwrap();
    executable
}

/// The command that runs a fixture tool. The shell only reads the script, so
/// the spawn succeeds while a process another test forked still holds a copy
/// of the script's write handle, where executing the script itself fails with
/// "text file busy".
fn fixture_command(executable: &Path) -> Command {
    let mut command = Command::new("/bin/sh");
    command.arg(executable);
    command
}

fn process(error: ShaderLibraryBuildError, kind: ProcessRunErrorKind) -> ProcessRunError {
    let ShaderLibraryBuildError::Process(error) = error else {
        panic!("lost shader process error: {error}")
    };
    assert_eq!(error.kind, kind);
    assert!(error.cleanup_complete, "{error}");
    error
}

fn assert_tool_exited(executable: &Path) {
    for extension in ["pid", "child"] {
        let pid = std::fs::read_to_string(executable.with_extension(extension)).unwrap();
        assert!(
            !Command::new("kill")
                .args(["-0", pid.trim()])
                .output()
                .unwrap()
                .status
                .success(),
            "Metal tool process {pid} survived"
        );
    }
}

#[test]
fn player_shader_preparation_observes_control_before_composition() {
    for canceled in [false, true] {
        let result = crate::build_player_shader_library(
            &[],
            &[],
            &[],
            &[super::super::ShaderBackend::Metal],
            Some(Instant::now()),
            &|| canceled,
        );
        process(
            result.err().expect("shader build must observe its control"),
            if canceled {
                ProcessRunErrorKind::Canceled
            } else {
                ProcessRunErrorKind::Deadline
            },
        );
    }
}

#[test]
fn metallib_uses_the_remaining_budget_after_air_compilation() {
    let directory = tempfile::tempdir().unwrap();
    let executable = tool(
        directory.path(),
        "if [ \"$3\" = metal ]; then\nfor last do :; done\nprintf compiled > \"$last\"\nelse\necho $$ > \"$0.pid\"\nsleep 30 &\necho $! > \"$0.child\"\nwait\nfi",
    );
    let source = directory.path().join("source.metal");
    let air = directory.path().join("compiled.air");
    let deadline = Instant::now() + Duration::from_secs(3);
    compile_air(
        &mut fixture_command(&executable),
        &source,
        &air,
        Some(deadline),
        &|| false,
    )
    .unwrap();
    assert_eq!(std::fs::read(&air).unwrap(), b"compiled");
    std::thread::sleep(
        deadline
            .saturating_duration_since(Instant::now())
            .saturating_sub(Duration::from_secs(1)),
    );
    let measurement = acacia_benchmark_support::MeasurementTimer::start();
    let error = link_metallib(
        &mut fixture_command(&executable),
        &[air],
        &directory.path().join("library.metallib"),
        Some(deadline),
        &|| false,
    )
    .unwrap_err();
    measurement.finish("shader.metal.shared-budget-cleanup");
    process(error, ProcessRunErrorKind::Deadline);
    assert_tool_exited(&executable);
}

#[test]
fn canceling_metal_compilation_terminates_its_descendants() {
    let directory = tempfile::tempdir().unwrap();
    let executable = tool(
        directory.path(),
        "echo $$ > \"$0.pid\"\nsleep 30 &\necho $! > \"$0.child\"\nwait",
    );
    let canceled = Arc::new(AtomicBool::new(false));
    let signal = Arc::clone(&canceled);
    let marker = executable.with_extension("child");
    let trigger = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !marker.exists() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(marker.exists(), "Metal compiler never started");
        signal.store(true, Ordering::Release);
    });
    let error = compile_air(
        &mut fixture_command(&executable),
        &directory.path().join("source.metal"),
        &directory.path().join("output.air"),
        Some(Instant::now() + Duration::from_secs(5)),
        &|| canceled.load(Ordering::Acquire),
    )
    .unwrap_err();
    trigger.join().unwrap();
    process(error, ProcessRunErrorKind::Canceled);
    assert_tool_exited(&executable);
}

#[test]
fn ordinary_compiler_failure_keeps_both_diagnostic_streams() {
    let directory = tempfile::tempdir().unwrap();
    let executable = tool(
        directory.path(),
        "echo compiler-note\necho invalid-shader >&2\nexit 7",
    );
    let error = compile_air(
        &mut fixture_command(&executable),
        &directory.path().join("source.metal"),
        &directory.path().join("output.air"),
        None,
        &|| false,
    )
    .unwrap_err();
    assert!(matches!(&error, ShaderLibraryBuildError::Other(_)));
    let message = error.to_string();
    assert!(message.contains("compiler-note"));
    assert!(message.contains("invalid-shader"));
}

/// A process another test forks can hold a copy of a fixture's write handle
/// until it execs. Executing a file while a write handle is open fails with
/// "text file busy", so a fixture tool must still run in that state.
#[test]
fn fixture_tool_runs_while_another_process_holds_its_write_handle() {
    let directory = tempfile::tempdir().unwrap();
    let executable = tool(
        directory.path(),
        "for last do :; done\nprintf compiled > \"$last\"",
    );
    let _inherited = std::fs::OpenOptions::new()
        .append(true)
        .open(&executable)
        .unwrap();
    let air = directory.path().join("compiled.air");
    compile_air(
        &mut fixture_command(&executable),
        &directory.path().join("source.metal"),
        &air,
        None,
        &|| false,
    )
    .unwrap();
    assert_eq!(std::fs::read(&air).unwrap(), b"compiled");
}
