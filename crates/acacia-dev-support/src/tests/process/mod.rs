use std::time::Instant;
#[cfg(unix)]
use std::{
    path::{Path, PathBuf},
    process::Stdio,
};

use super::*;
#[cfg(unix)]
use wait_timeout::ChildExt;

#[cfg(unix)]
fn assert_recorded_process_is_gone(pid_file: &Path) {
    let process_id = recorded_process_id(pid_file);
    // A killed descendant stays a zombie until its new parent reaps it, and
    // signal zero still finds a zombie, so the reaper gets a moment.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        // SAFETY: signal zero only probes the recorded process ID.
        let result = unsafe { libc::kill(process_id, 0) };
        let error = std::io::Error::last_os_error();
        if result == -1 {
            assert_eq!(
                error.raw_os_error(),
                Some(libc::ESRCH),
                "probing descendant PID {process_id} failed unexpectedly"
            );
            return;
        }
        assert!(Instant::now() < deadline, "descendant PID {process_id} is still alive");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(unix)]
fn recorded_process_id(pid_file: &Path) -> i32 {
    std::fs::read_to_string(pid_file)
        .expect("read recorded descendant PID")
        .trim()
        .parse::<i32>()
        .expect("parse recorded descendant PID")
}

#[cfg(unix)]
struct SignalHelperGuard {
    child: std::process::Child,
    reaped: bool,
}

#[cfg(unix)]
impl SignalHelperGuard {
    fn new(child: std::process::Child) -> Self {
        Self { child, reaped: false }
    }

    fn mark_reaped(&mut self) {
        self.reaped = true;
    }
}

#[cfg(unix)]
impl std::ops::Deref for SignalHelperGuard {
    type Target = std::process::Child;

    fn deref(&self) -> &Self::Target {
        &self.child
    }
}

#[cfg(unix)]
impl std::ops::DerefMut for SignalHelperGuard {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.child
    }
}

#[cfg(unix)]
impl Drop for SignalHelperGuard {
    fn drop(&mut self) {
        if self.reaped || matches!(self.child.try_wait(), Ok(Some(_))) {
            return;
        }
        // SAFETY: the helper is this test's child; SIGTERM lets the helper's
        // installed handler kill its registered process groups.
        unsafe {
            libc::kill(self.child.id() as i32, libc::SIGTERM);
        }
        if matches!(self.child.wait_timeout(Duration::from_secs(2)), Ok(Some(_))) {
            return;
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(unix)]
fn wait_for_file(path: &Path, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while !std::fs::metadata(path).is_ok_and(|metadata| metadata.is_file() && metadata.len() > 0) {
        assert!(
            Instant::now() < deadline,
            "{} was not created with content",
            path.display()
        );
        std::thread::yield_now();
    }
}

#[cfg(unix)]
const SPAWN_FAILURE_HELPER_ENV: &str = "ACACIA_TEST_SPAWN_FAILURE_HELPER";
#[cfg(unix)]
const SPAWN_FAILURE_READY_ENV: &str = "ACACIA_TEST_SPAWN_FAILURE_READY";

#[cfg(unix)]
#[test]
fn spawn_failure_resets_signal_state() {
    if std::env::var_os(SPAWN_FAILURE_HELPER_ENV).is_some() {
        let error = run_captured_command(
            &mut Command::new("/acacia/definitely/missing/program"),
            Duration::from_secs(5),
        )
        .unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::NotFound);
        std::fs::write(
            std::env::var_os(SPAWN_FAILURE_READY_ENV).expect("spawn-failure ready path"),
            "ready",
        )
        .unwrap();
        std::thread::sleep(Duration::from_secs(60));
        panic!("spawn-failure helper was not terminated");
    }

    let temp = tempfile::tempdir().unwrap();
    let ready = temp.path().join("spawn-failure-ready");
    let mut helper = SignalHelperGuard::new(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "process::tests::spawn_failure_resets_signal_state",
                "--nocapture",
            ])
            .env(SPAWN_FAILURE_HELPER_ENV, "1")
            .env(SPAWN_FAILURE_READY_ENV, &ready)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    wait_for_file(&ready, Duration::from_secs(5));
    // SAFETY: `kill` takes integers only; `helper` is the spawn-failure helper this guard spawned
    // and has not reaped yet (`mark_reaped` comes after the wait below), so its PID still names
    // that process.
    assert_eq!(unsafe { libc::kill(helper.id() as i32, libc::SIGTERM) }, 0);
    let status = helper
        .wait_timeout(Duration::from_secs(5))
        .unwrap()
        .expect("spawn-failure helper did not terminate");
    helper.mark_reaped();
    assert_eq!(status.code(), Some(143));
}

#[cfg(unix)]
const SPAWN_WINDOW_HELPER_ENV: &str = "ACACIA_TEST_SPAWN_WINDOW_HELPER";
#[cfg(unix)]
const SPAWN_WINDOW_READY_ENV: &str = "ACACIA_TEST_SPAWN_WINDOW_READY";
#[cfg(unix)]
const SPAWN_WINDOW_RELEASE_ENV: &str = "ACACIA_TEST_SPAWN_WINDOW_RELEASE";

#[cfg(unix)]
#[test]
fn signal_during_spawn_is_cleaned_after_registration() {
    if std::env::var_os(SPAWN_WINDOW_HELPER_ENV).is_some() {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::process::CommandExt;

        let ready = CString::new(
            std::env::var_os(SPAWN_WINDOW_READY_ENV)
                .expect("spawn-window ready path")
                .as_bytes(),
        )
        .unwrap();
        let release = CString::new(
            std::env::var_os(SPAWN_WINDOW_RELEASE_ENV)
                .expect("spawn-window release path")
                .as_bytes(),
        )
        .unwrap();
        let mut command = Command::new("sh");
        command.args(["-c", "sleep 60"]);
        // SAFETY: The closure runs in the forked child before `exec` and uses only
        // async-signal-safe `open`, `write`, `close`, and `access`. `ready` and `release` are
        // `CString`s moved into the closure, so their pointers are NUL-terminated paths for every
        // call, `bytes` is a 5-byte literal passed with its own length, and `last_os_error` only
        // reads `errno` without allocating.
        unsafe {
            command.pre_exec(move || {
                let descriptor = libc::open(ready.as_ptr(), libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC, 0o600);
                if descriptor == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                let bytes = b"ready";
                if libc::write(descriptor, bytes.as_ptr().cast(), bytes.len()) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                libc::close(descriptor);
                while libc::access(release.as_ptr(), libc::F_OK) == -1 {
                    std::hint::spin_loop();
                }
                Ok(())
            });
        }
        let error = run_captured_command(&mut command, Duration::from_secs(10))
            .expect_err("pending signal must interrupt the verifier wait");
        assert_eq!(error.kind(), std::io::ErrorKind::Interrupted);
        return;
    }

    let temp = tempfile::tempdir().unwrap();
    let ready = temp.path().join("spawn-window-ready");
    let release = temp.path().join("spawn-window-release");
    let mut helper = SignalHelperGuard::new(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "process::tests::signal_during_spawn_is_cleaned_after_registration",
                "--nocapture",
            ])
            .env(SPAWN_WINDOW_HELPER_ENV, "1")
            .env(SPAWN_WINDOW_READY_ENV, &ready)
            .env(SPAWN_WINDOW_RELEASE_ENV, &release)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    wait_for_file(&ready, Duration::from_secs(5));
    // SAFETY: The spawn-window helper was spawned above and the guard has not reaped it, so
    // `helper.id()` still names that live child; `kill` passes no memory, only the PID and
    // `SIGTERM`.
    assert_eq!(unsafe { libc::kill(helper.id() as i32, libc::SIGTERM) }, 0);
    std::fs::write(&release, "release").unwrap();
    let status = helper
        .wait_timeout(Duration::from_secs(10))
        .unwrap()
        .expect("spawn-window helper did not terminate");
    helper.mark_reaped();
    assert!(status.success(), "spawn-window helper failed: {status}");
}

#[cfg(unix)]
const CAPTURE_SIGNAL_HELPER_ENV: &str = "ACACIA_TEST_CAPTURE_SIGNAL_HELPER";
#[cfg(unix)]
const CAPTURE_SIGNAL_ROOT_ENV: &str = "ACACIA_TEST_CAPTURE_SIGNAL_ROOT";
#[cfg(unix)]
const CAPTURE_SIGNAL_PID_FILE_ENV: &str = "ACACIA_TEST_CAPTURE_SIGNAL_PID_FILE";

#[cfg(unix)]
#[test]
fn termination_signal_cleans_captured_helper_descendants() {
    if std::env::var_os(CAPTURE_SIGNAL_HELPER_ENV).is_some() {
        let root = PathBuf::from(std::env::var_os(CAPTURE_SIGNAL_ROOT_ENV).expect("helper root"));
        let mut command = Command::new("sh");
        command
            .current_dir(&root)
            .args([
                "-c",
                "sleep 60 & printf '%s\\n' \"$!\" > \"$ACACIA_TEST_CAPTURE_SIGNAL_PID_FILE\"; wait",
            ])
            .env(
                CAPTURE_SIGNAL_PID_FILE_ENV,
                std::env::var_os(CAPTURE_SIGNAL_PID_FILE_ENV).expect("helper PID file"),
            );
        let error = run_captured_command(&mut command, Duration::from_secs(60)).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::Interrupted);
        panic!("captured helper returned after termination signal");
    }

    let temp = tempfile::tempdir().unwrap();
    let pid_file = temp.path().join("captured-child.pid");
    let mut helper = SignalHelperGuard::new(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "process::tests::termination_signal_cleans_captured_helper_descendants",
                "--nocapture",
            ])
            .env(CAPTURE_SIGNAL_HELPER_ENV, "1")
            .env(CAPTURE_SIGNAL_ROOT_ENV, temp.path())
            .env(CAPTURE_SIGNAL_PID_FILE_ENV, &pid_file)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    wait_for_file(&pid_file, Duration::from_secs(5));
    // SAFETY: `helper` is still unreaped when it is signalled (the guard reaps it only after the
    // wait below), so the PID cannot have been reused, and `kill` takes integer arguments only.
    assert_eq!(unsafe { libc::kill(helper.id() as i32, libc::SIGTERM) }, 0);
    let status = helper
        .wait_timeout(Duration::from_secs(5))
        .unwrap()
        .expect("captured-output signal helper did not terminate");
    helper.mark_reaped();
    assert!(!status.success(), "signal helper unexpectedly succeeded");
    assert_recorded_process_is_gone(&pid_file);
}

#[cfg(unix)]
const MULTI_SIGNAL_HELPER_ENV: &str = "ACACIA_TEST_MULTI_SIGNAL_HELPER";
#[cfg(unix)]
const MULTI_SIGNAL_FIRST_PID_ENV: &str = "ACACIA_TEST_MULTI_SIGNAL_FIRST_PID";
#[cfg(unix)]
const MULTI_SIGNAL_SECOND_PID_ENV: &str = "ACACIA_TEST_MULTI_SIGNAL_SECOND_PID";

#[cfg(unix)]
#[test]
fn termination_signal_cleans_all_concurrent_process_groups() {
    if std::env::var_os(MULTI_SIGNAL_HELPER_ENV).is_some() {
        let mut first_command = Command::new("sh");
        first_command
            .args([
                "-c",
                "sleep 60 & printf '%s\\n' \"$!\" > \"$ACACIA_TEST_MULTI_SIGNAL_FIRST_PID\"; wait",
            ])
            .env(
                MULTI_SIGNAL_FIRST_PID_ENV,
                std::env::var_os(MULTI_SIGNAL_FIRST_PID_ENV).expect("first PID file"),
            );
        let mut second_command = Command::new("sh");
        second_command
            .args([
                "-c",
                "sleep 60 & printf '%s\\n' \"$!\" > \"$ACACIA_TEST_MULTI_SIGNAL_SECOND_PID\"; wait",
            ])
            .env(
                MULTI_SIGNAL_SECOND_PID_ENV,
                std::env::var_os(MULTI_SIGNAL_SECOND_PID_ENV).expect("second PID file"),
            );
        std::thread::scope(|scope| {
            let first = scope.spawn(|| run_captured_command(&mut first_command, Duration::from_secs(60)));
            let second = scope.spawn(|| run_captured_command(&mut second_command, Duration::from_secs(60)));
            let first_error = first
                .join()
                .unwrap()
                .expect_err("termination signal must interrupt the first process");
            let second_error = second
                .join()
                .unwrap()
                .expect_err("termination signal must interrupt the second process");
            assert_eq!(first_error.kind(), std::io::ErrorKind::Interrupted);
            assert_eq!(second_error.kind(), std::io::ErrorKind::Interrupted);
        });
        return;
    }

    let temp = tempfile::tempdir().unwrap();
    let first_pid = temp.path().join("first-child.pid");
    let second_pid = temp.path().join("second-child.pid");
    let mut helper = SignalHelperGuard::new(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "process::tests::termination_signal_cleans_all_concurrent_process_groups",
                "--nocapture",
            ])
            .env(MULTI_SIGNAL_HELPER_ENV, "1")
            .env(MULTI_SIGNAL_FIRST_PID_ENV, &first_pid)
            .env(MULTI_SIGNAL_SECOND_PID_ENV, &second_pid)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap(),
    );
    wait_for_file(&first_pid, Duration::from_secs(5));
    wait_for_file(&second_pid, Duration::from_secs(5));
    // SAFETY: helper is a live child PID owned by this test.
    assert_eq!(unsafe { libc::kill(helper.id() as i32, libc::SIGTERM) }, 0);
    let status = helper
        .wait_timeout(Duration::from_secs(10))
        .unwrap()
        .expect("multi-process signal helper did not terminate");
    helper.mark_reaped();
    assert!(status.success(), "multi-process signal helper failed: {status}");
    assert_recorded_process_is_gone(&first_pid);
    assert_recorded_process_is_gone(&second_pid);
}

const CAPTURE_OUTPUT_MODE_ENV: &str = "ACACIA_TEST_CAPTURE_OUTPUT_MODE";

fn capture_output_test_command(mode: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "process::tests::captured_output_is_bounded_and_drains_both_streams",
            "--nocapture",
        ])
        .env(CAPTURE_OUTPUT_MODE_ENV, mode);
    command
}

#[test]
fn captured_output_is_bounded_and_drains_both_streams() {
    match std::env::var(CAPTURE_OUTPUT_MODE_ENV).as_deref() {
        Ok("large") => {
            let stdout = vec![b'o'; 512 * 1024];
            let stderr = vec![b'e'; 512 * 1024];
            std::io::Write::write_all(&mut std::io::stdout().lock(), &stdout).unwrap();
            std::io::Write::write_all(&mut std::io::stderr().lock(), &stderr).unwrap();
            return;
        }
        Ok("hang") => {
            std::thread::sleep(Duration::from_secs(60));
            panic!("captured-output timeout helper was not terminated");
        }
        #[cfg(windows)]
        Ok("tree-exit" | "tree-hang") => {
            let mut descendant = capture_output_test_command("hang").spawn().unwrap();
            std::fs::write(
                std::env::var_os("ACACIA_TEST_DESCENDANT_PID").unwrap(),
                descendant.id().to_string(),
            )
            .unwrap();
            if std::env::var(CAPTURE_OUTPUT_MODE_ENV).unwrap() == "tree-hang" {
                std::thread::sleep(Duration::from_secs(60));
            } else {
                std::process::exit(0);
            }
            descendant.wait().unwrap();
        }
        Ok(mode) => panic!("unexpected captured-output helper mode {mode:?}"),
        Err(_) => {}
    }

    let output = run_captured_command(&mut capture_output_test_command("large"), Duration::from_secs(10)).unwrap();
    assert!(output.status.success());
    assert!(output.stdout.windows(64).any(|window| window == [b'o'; 64]));
    assert!(output.stderr.windows(64).any(|window| window == [b'e'; 64]));

    let started = Instant::now();
    let error = run_captured_command(&mut capture_output_test_command("hang"), Duration::from_millis(100)).unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "captured-output timeout exceeded its cleanup bound"
    );
}

const RELAY_MODE_ENV: &str = "ACACIA_TEST_RELAY_MODE";
const RELAY_RELEASE_ENV: &str = "ACACIA_TEST_RELAY_RELEASE";

fn relay_test_command(mode: &str, release: &std::path::Path) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "process::tests::relayed_output_is_passed_on_while_the_helper_runs",
            "--nocapture",
        ])
        .env(RELAY_MODE_ENV, mode)
        .env(RELAY_RELEASE_ENV, release);
    command
}

/// Reads lines until one ends with `wanted`; panics when the stream ends
/// first. With one test thread libtest writes a test's name before its body
/// runs and leaves the line open, so the body's first line follows the name.
fn read_until(lines: &mut impl std::io::BufRead, wanted: &str) {
    let mut line = String::new();
    loop {
        line.clear();
        let read = lines.read_line(&mut line).unwrap();
        assert_ne!(read, 0, "the stream ended before `{wanted}`");
        if line.trim_end().ends_with(wanted) {
            return;
        }
    }
}

#[test]
fn relayed_output_is_passed_on_while_the_helper_runs() {
    let release = std::env::var_os(RELAY_RELEASE_ENV).map(std::path::PathBuf::from);
    match std::env::var(RELAY_MODE_ENV).as_deref() {
        Ok("speaker") => {
            let release = release.unwrap();
            std::io::Write::write_all(&mut std::io::stdout().lock(), b"out before\n").unwrap();
            std::io::Write::write_all(&mut std::io::stderr().lock(), b"err before\n").unwrap();
            let deadline = Instant::now() + Duration::from_secs(30);
            while !release.exists() {
                assert!(Instant::now() < deadline, "the speaker was never released");
                std::thread::sleep(Duration::from_millis(5));
            }
            std::io::Write::write_all(&mut std::io::stdout().lock(), b"out after\n").unwrap();
            std::io::Write::write_all(&mut std::io::stderr().lock(), b"err after\n").unwrap();
            return;
        }
        Ok("relayer") => {
            let output = run_relayed_command(&mut relay_test_command("speaker", &release.unwrap()), None).unwrap();
            assert!(output.status.success());
            let stdout = String::from_utf8(output.stdout).unwrap();
            let stderr = String::from_utf8(output.stderr).unwrap();
            assert!(
                stdout.contains("out before\n") && stdout.contains("out after\n"),
                "{stdout}"
            );
            assert!(
                stderr.contains("err before\n") && stderr.contains("err after\n"),
                "{stderr}"
            );
            assert!(
                !stdout.contains("err before") && !stderr.contains("out before"),
                "{stdout}\n{stderr}"
            );
            return;
        }
        Ok(mode) => panic!("unexpected relay helper mode {mode:?}"),
        Err(_) => {}
    }

    let directory = tempfile::tempdir().unwrap();
    let release = directory.path().join("release");
    let mut relayer = relay_test_command("relayer", &release)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdout = std::io::BufReader::new(relayer.stdout.take().unwrap());
    let mut stderr = std::io::BufReader::new(relayer.stderr.take().unwrap());
    // The speaker holds its second lines back until the release file is
    // there, so both first lines are read here while it still runs.
    read_until(&mut stdout, "out before");
    read_until(&mut stderr, "err before");
    std::fs::write(&release, b"").unwrap();
    read_until(&mut stdout, "out after");
    read_until(&mut stderr, "err after");
    assert!(relayer.wait().unwrap().success());

    let started = Instant::now();
    let error = run_relayed_command(
        &mut capture_output_test_command("hang"),
        Some(Duration::from_millis(100)),
    )
    .unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "relayed-output timeout exceeded its cleanup bound"
    );
}

#[cfg(windows)]
#[test]
fn windows_job_cleans_descendants_after_exit_and_timeout() {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, WAIT_OBJECT_0},
        System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
    };

    let temp = tempfile::tempdir().unwrap();
    let pid_file = temp.path().join("descendant.pid");
    for mode in ["tree-exit", "tree-hang"] {
        let result = run_captured_command(
            capture_output_test_command(mode).env("ACACIA_TEST_DESCENDANT_PID", &pid_file),
            Duration::from_secs(2),
        );
        if mode == "tree-exit" {
            assert!(result.unwrap().status.success());
        } else {
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
        }
        let pid = std::fs::read_to_string(&pid_file).unwrap().parse().unwrap();
        // SAFETY: OpenProcess opens only a wait handle to the fixture's recorded PID.
        // A non-null handle is waited on and then closed exactly once.
        unsafe {
            let handle = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
            if !handle.is_null() {
                let result = WaitForSingleObject(handle, 5000);
                CloseHandle(handle);
                assert_eq!(result, WAIT_OBJECT_0, "descendant remained alive");
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn normal_exit_kills_background_descendants() {
    let directory = tempfile::tempdir().unwrap();
    let pid_file = directory.path().join("descendant.pid");
    let output = run_captured_command(
        Command::new("/bin/sh")
            .arg("-c")
            .arg("sleep 60 & echo $! > \"$1\"")
            .arg("sh")
            .arg(&pid_file),
        Duration::from_secs(10),
    )
    .unwrap();
    assert!(output.status.success());
    assert_recorded_process_is_gone(&pid_file);
}
