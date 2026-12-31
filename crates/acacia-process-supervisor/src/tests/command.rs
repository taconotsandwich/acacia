use std::{
    env,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[cfg(unix)]
use rustix::process::{Pid, Signal, kill_process, setsid};

use super::{ProcessRunError, ProcessRunErrorKind, run_captured};
use crate::capture::{MAX_CAPTURE_BYTES_PER_STREAM, MAX_DISPLAY_BYTES_PER_STREAM, read_bounded_pipe};

const CHILD_MODE: &str = "ACACIA_C11_BOUNDED_CHILD_MODE";
const CHILD_FILTER: &str = "command::tests::contained_subprocess_child";
const CHILD_ARGUMENTS: [&str; 5] = ["--exact", CHILD_FILTER, "--ignored", "--nocapture", "--test-threads=1"];

#[test]
fn bounded_subprocess_captures_both_streams() {
    let output = run_child("success", Duration::from_secs(5)).expect("bounded child should complete");
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("bounded-child-stdout"));
    assert!(String::from_utf8_lossy(&output.stderr).contains("bounded-child-stderr"));
}

#[test]
fn bounded_subprocess_force_kills_and_reaps_timeout() {
    let started = Instant::now();
    let failure = run_child("timeout", Duration::from_millis(200)).expect_err("child should time out");
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(failure.kind, ProcessRunErrorKind::Deadline);
    assert!(failure.cleanup_complete, "{failure}");
    let display = failure.to_string();
    assert!(display.contains("stdout:"), "{display}");
    assert!(display.contains("stderr:"), "{display}");
}

#[test]
fn bounded_subprocess_contains_a_descendant_that_retains_output_handles() {
    let started = Instant::now();
    let failure = run_child("spawn-descendant", Duration::from_secs(2))
        .expect_err("a surviving descendant must invalidate bounded completion");
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(failure.kind, ProcessRunErrorKind::Descendants);
    assert!(failure.cleanup_complete, "{failure}");
    assert!(
        String::from_utf8_lossy(&failure.stdout).contains("bounded-child-stdout"),
        "{failure}"
    );
}

#[test]
fn leftover_descendant_error_names_remaining_command_line() {
    let directory = tempfile::tempdir().unwrap();
    let child_name = if cfg!(windows) {
        "acacia-leftover-child.exe"
    } else {
        "acacia-leftover-child"
    };
    let mut command = command_leaving(&[&named_program(directory.path(), child_name)]);

    let started = Instant::now();
    let failure = run_captured(
        &mut command,
        "short-lived root",
        Some(started + Duration::from_secs(5)),
        &|| false,
        &[],
    )
    .expect_err("a surviving named descendant must fail bounded completion");
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(failure.kind, ProcessRunErrorKind::Descendants);
    assert!(failure.cleanup_complete, "{failure}");
    let rendered = failure.to_string();
    assert!(
        rendered.contains(child_name) && rendered.contains("--test-threads=1"),
        "expected leftover descendant command line in error, got: {rendered}"
    );
}

/// This test program under the file name `name` in `directory`.
fn named_program(directory: &Path, name: &str) -> PathBuf {
    let program = directory.join(name);
    let current_exe = env::current_exe().expect("current test executable");
    if std::fs::hard_link(&current_exe, &program).is_err() {
        let contents = std::fs::File::open(&current_exe).expect("open the test executable");
        crate::write_executable(&program, contents).expect("stage the named program");
    }
    program
}

/// A command that starts each of `programs` and ends while they run.
fn command_leaving(programs: &[&Path]) -> Command {
    let mut command = child_command("spawn-named-descendant");
    command.env("ACACIA_NAMED_DESCENDANT_EXE", env::join_paths(programs).unwrap());
    command
}

fn helper_name(stem: &str) -> String {
    format!("{stem}{}", env::consts::EXE_SUFFIX)
}

#[test]
fn a_named_helper_that_outlives_the_command_is_ended_and_the_run_succeeds() {
    let directory = tempfile::tempdir().unwrap();
    let name = helper_name("acacia-helper");
    let helper = named_program(directory.path(), &name);
    // Someone else's process of the same program is not the command's to end.
    let mut bystander = Command::new(&helper);
    bystander
        .args(CHILD_ARGUMENTS)
        .env(CHILD_MODE, "timeout")
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut bystander = bystander.spawn().unwrap();

    let mut command = command_leaving(&[&helper]);
    let started = Instant::now();
    let result = run_captured(
        &mut command,
        "root with a helper",
        None,
        &|| false,
        &["acacia-other", &name],
    );
    let bystander_runs = bystander.try_wait().unwrap().is_none();
    bystander.kill().unwrap();
    bystander.wait().unwrap();

    let output = result.unwrap();
    assert!(output.status.success());
    assert!(started.elapsed() < Duration::from_secs(10));
    let stdout = String::from_utf8_lossy(&output.stdout);
    let helper_id = stdout
        .lines()
        .find_map(|line| line.strip_prefix("descendant-id="))
        .unwrap()
        .parse()
        .unwrap();
    // An ended helper is reaped by init, which may take a moment.
    let deadline = Instant::now() + Duration::from_secs(5);
    while crate::process_is_running(helper_id).unwrap() && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(5));
    }
    assert!(!crate::process_is_running(helper_id).unwrap());
    assert!(bystander_runs, "a process the command did not start was ended");
}

#[test]
fn any_other_descendant_fails_the_run_also_beside_a_named_helper() {
    let directory = tempfile::tempdir().unwrap();
    let name = helper_name("acacia-helper");
    let other_name = helper_name("acacia-helper-other");
    let helper = named_program(directory.path(), &name);
    let other = named_program(directory.path(), &other_name);
    for programs in [vec![other.as_path()], vec![helper.as_path(), other.as_path()]] {
        let mut command = command_leaving(&programs);
        let failure = run_captured(&mut command, "root with a stranger", None, &|| false, &[&name])
            .expect_err("a descendant nobody named must fail the run");
        assert_eq!(failure.kind, ProcessRunErrorKind::Descendants);
        assert!(failure.cleanup_complete, "{failure}");
        assert!(failure.to_string().contains(&other_name), "{failure}");
    }
}

#[test]
fn cancellation_interrupts_a_hung_command_and_its_descendant() {
    let directory = tempfile::tempdir().unwrap();
    let ready = directory.path().join("descendant-ready");
    let mut command = child_command("spawn-hung-descendant");
    command.env("ACACIA_CONTAINED_CHILD_READY", &ready);
    let started = Instant::now();
    let failure = run_captured(
        &mut command,
        "canceled build",
        Some(started + Duration::from_secs(5)),
        &|| ready.exists(),
        &[],
    )
    .expect_err("cancellation must stop the process group");
    assert_eq!(failure.kind, ProcessRunErrorKind::Canceled);
    assert!(failure.cleanup_complete, "{failure}");
    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(String::from_utf8_lossy(&failure.stdout).contains("bounded-child-stdout"));
}

#[cfg(unix)]
#[test]
fn cancellation_stops_a_child_forked_while_the_group_is_killed() {
    // A child forked while its group is signaled can miss that signal. A
    // shell that forks back to back puts the kill inside that window.
    let directory = tempfile::tempdir().unwrap();
    let forking = directory.path().join("forking");
    for _ in 0..5 {
        let mut command = Command::new("sh");
        command.env("ACACIA_FORKING", &forking).args([
            "-c",
            ": > \"$ACACIA_FORKING\"; while :; do sleep 30 & kill $!; wait; done",
        ]);
        let started = Instant::now();
        let failure = run_captured(&mut command, "forking tool", None, &|| forking.exists(), &[])
            .expect_err("cancellation must stop the forking tool");
        std::fs::remove_file(&forking).unwrap();
        assert_eq!(failure.kind, ProcessRunErrorKind::Canceled);
        assert!(failure.cleanup_complete, "{failure}");
        assert!(started.elapsed() < Duration::from_secs(5));
    }
}

#[test]
fn expired_deadline_or_prior_cancellation_does_not_spawn() {
    let mut command = Command::new("acacia-command-that-does-not-exist");
    let deadline = Instant::now();
    let failure = run_captured(&mut command, "expired build", Some(deadline), &|| false, &[]).unwrap_err();
    assert_eq!(failure.kind, ProcessRunErrorKind::Deadline);
    assert!(failure.cleanup_complete);
    let failure = run_captured(&mut command, "canceled build", None, &|| true, &[]).unwrap_err();
    assert_eq!(failure.kind, ProcessRunErrorKind::Canceled);
    assert!(failure.cleanup_complete);
}

#[test]
fn missing_program_reports_cleanup_completion_once() {
    let program = "acacia-command-that-does-not-exist";
    let mut command = Command::new(program);
    let description = format!("run {program}");
    let failure = run_captured(&mut command, &description, None, &|| false, &[])
        .expect_err("a missing program must fail to spawn");
    assert_eq!(failure.kind, ProcessRunErrorKind::Spawn);
    let display = failure.to_string();
    assert_eq!(display.matches("cleanup-complete=").count(), 1, "{display}");
    assert!(display.contains(program), "{display}");
}

#[cfg(unix)]
#[test]
fn escaped_descendant_holding_a_pipe_reports_incomplete_cleanup() {
    let directory = tempfile::tempdir().unwrap();
    let ready = directory.path().join("escaped-child");
    let mut command = child_command("spawn-escaped-descendant");
    command.env("ACACIA_CONTAINED_CHILD_READY", &ready);
    let started = Instant::now();
    let result = run_captured(
        &mut command,
        "escaped child",
        Some(started + Duration::from_secs(2)),
        &|| false,
        &[],
    );
    let process_id: u32 = std::fs::read_to_string(&ready).unwrap().parse().unwrap();
    let process_id = Pid::from_raw(i32::try_from(process_id).unwrap()).expect("nonzero helper PID");
    // Unix process groups cannot contain a descendant that creates a session.
    // The fixture owns this escaped process and must clean it up explicitly.
    let _ = kill_process(process_id, Signal::KILL);
    let failure = result.expect_err("inherited pipe handles must not look like successful capture");
    assert_eq!(failure.kind, ProcessRunErrorKind::Capture);
    assert!(!failure.cleanup_complete, "{failure}");
    assert!(failure.to_string().contains("output pipes did not close"));
    assert!(started.elapsed() < Duration::from_secs(7));
}

#[test]
fn bounded_subprocess_rejects_floods_on_each_output_stream() {
    for (mode, stream) in [("oversize-stdout", "stdout"), ("oversize-stderr", "stderr")] {
        let started = Instant::now();
        let failure =
            run_child(mode, Duration::from_secs(5)).expect_err("oversized output must invalidate bounded completion");
        assert!(started.elapsed() < Duration::from_secs(5));
        assert_eq!(failure.kind, ProcessRunErrorKind::Capture);
        let rendered = failure.to_string();
        assert!(rendered.contains(&format!("child {stream} exceeded the 8388608-byte capture limit")));
        assert!(
            rendered.len() < 2 * MAX_DISPLAY_BYTES_PER_STREAM + 4096,
            "overflow diagnostic must use bounded output previews"
        );
    }
}

#[test]
fn pipe_reader_stores_the_limit_and_consumes_only_one_overflow_byte() {
    let consumed = Arc::new(AtomicUsize::new(0));
    let capture = read_bounded_pipe(CountingFlood {
        remaining: MAX_CAPTURE_BYTES_PER_STREAM + 4096,
        consumed: Arc::clone(&consumed),
    });

    assert!(capture.overflowed);
    assert!(capture.failure.is_none());
    assert_eq!(capture.bytes.len(), MAX_CAPTURE_BYTES_PER_STREAM);
    assert_eq!(consumed.load(Ordering::SeqCst), MAX_CAPTURE_BYTES_PER_STREAM + 1);
}

#[test]
#[ignore = "subprocess helper selected exactly by its contained parent"]
#[expect(
    clippy::zombie_processes,
    reason = "the fixture exits without waiting so process containment must reap its descendant"
)]
fn contained_subprocess_child() {
    let Some(mode) = env::var_os(CHILD_MODE) else {
        return;
    };
    io::stdout().write_all(b"bounded-child-stdout\n").unwrap();
    io::stdout().flush().unwrap();
    io::stderr().write_all(b"bounded-child-stderr\n").unwrap();
    io::stderr().flush().unwrap();
    #[cfg(unix)]
    if mode == "spawn-escaped-descendant" {
        child_command("escaped-descendant")
            .env(
                "ACACIA_CONTAINED_CHILD_READY",
                env::var_os("ACACIA_CONTAINED_CHILD_READY").unwrap(),
            )
            .spawn()
            .unwrap();
        let ready = std::path::PathBuf::from(env::var_os("ACACIA_CONTAINED_CHILD_READY").unwrap());
        let deadline = Instant::now() + Duration::from_secs(2);
        while !ready.exists() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(ready.exists());
        return;
    }
    #[cfg(unix)]
    if mode == "escaped-descendant" {
        setsid().expect("escape the process group into a new session");
        std::fs::write(
            env::var_os("ACACIA_CONTAINED_CHILD_READY").unwrap(),
            std::process::id().to_string(),
        )
        .unwrap();
        thread::sleep(Duration::from_secs(30));
    }
    if mode == "spawn-named-descendant" {
        let programs = env::var_os("ACACIA_NAMED_DESCENDANT_EXE").expect("named descendant executables");
        for program in env::split_paths(&programs) {
            let descendant = Command::new(program)
                .args(CHILD_ARGUMENTS)
                .env(CHILD_MODE, "timeout")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("spawn named descendant");
            println!("descendant-id={}", descendant.id());
        }
        return;
    }
    if mode == "spawn-descendant" || mode == "spawn-hung-descendant" {
        Command::new(env::current_exe().expect("current test executable"))
            .args(CHILD_ARGUMENTS)
            .env(CHILD_MODE, "timeout")
            .stdin(Stdio::null())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("spawn bounded descendant");
        if mode == "spawn-hung-descendant" {
            std::fs::write(env::var_os("ACACIA_CONTAINED_CHILD_READY").unwrap(), b"ready").unwrap();
            thread::sleep(Duration::from_secs(30));
        }
        return;
    }
    if mode == "timeout" {
        thread::sleep(Duration::from_secs(30));
    }
    if mode == "oversize-stdout" {
        io::stdout()
            .write_all(&vec![b'x'; MAX_CAPTURE_BYTES_PER_STREAM])
            .unwrap();
    }
    if mode == "oversize-stderr" {
        io::stderr()
            .write_all(&vec![b'x'; MAX_CAPTURE_BYTES_PER_STREAM])
            .unwrap();
    }
}

struct CountingFlood {
    remaining: usize,
    consumed: Arc<AtomicUsize>,
}

impl io::Read for CountingFlood {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = buffer.len().min(self.remaining);
        buffer[..read].fill(b'x');
        self.remaining -= read;
        self.consumed.fetch_add(read, Ordering::SeqCst);
        Ok(read)
    }
}

fn run_child(mode: &str, timeout: Duration) -> Result<std::process::Output, ProcessRunError> {
    run_captured(
        &mut child_command(mode),
        "bounded child fixture",
        Some(Instant::now() + timeout),
        &|| false,
        &[],
    )
}

fn child_command(mode: &str) -> Command {
    let mut command = Command::new(env::current_exe().expect("current test executable"));
    command.args(CHILD_ARGUMENTS).env(CHILD_MODE, mode);
    command
}
