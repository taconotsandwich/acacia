#[cfg(unix)]
#[test]
fn step_run_classifies_timeout() {
    let temp = tempfile::tempdir().unwrap();
    let step = test_step("controlled timeout", "sh", vec!["-c", "sleep 10"]);

    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 2,
                timeout: Duration::from_secs(3),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();

    assert_eq!(
        report.outcome,
        StepOutcome::TimedOut(Duration::from_secs(3))
    );
}

#[cfg(unix)]
fn assert_recorded_process_is_gone(pid_file: &Path) {
    let process_id = recorded_process_id(pid_file);
    // SAFETY: signal zero only probes the recorded process ID.
    let result = unsafe { libc::kill(process_id, 0) };
    let error = std::io::Error::last_os_error();
    assert_eq!(result, -1, "descendant PID {process_id} is still alive");
    assert_eq!(
        error.raw_os_error(),
        Some(libc::ESRCH),
        "probing descendant PID {process_id} failed unexpectedly"
    );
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
        Self {
            child,
            reaped: false,
        }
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
        // SAFETY: the helper is this test's child; SIGTERM lets its installed
        // supervisor handler terminate the isolated descendant group.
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
fn run_process_tree_step(
    name: &'static str,
    script: &'static str,
    timeout: Duration,
) -> (tempfile::TempDir, StepReport) {
    let temp = tempfile::tempdir().unwrap();
    let step = test_step(name, "sh", vec!["-c", script]);
    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 3,
                timeout,
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();
    (temp, report)
}

#[cfg(unix)]
#[test]
fn timed_out_step_returns_only_after_descendants_are_gone() {
    let (temp, report) = run_process_tree_step(
        "process tree timeout",
        "sleep 60 & printf '%s\\n' \"$!\" > child.pid; wait",
        Duration::from_secs(3),
    );

    assert_eq!(
        report.outcome,
        StepOutcome::TimedOut(Duration::from_secs(3))
    );
    assert_recorded_process_is_gone(&temp.path().join("child.pid"));
}

#[cfg(unix)]
#[test]
fn failed_step_returns_only_after_descendants_are_gone() {
    let (temp, report) = run_process_tree_step(
        "process tree failure",
        "sleep 60 & printf '%s\\n' \"$!\" > child.pid; exit 7",
        Duration::from_secs(15),
    );

    assert_eq!(
        report.outcome,
        StepOutcome::Failed("exit status 7".to_string())
    );
    assert_recorded_process_is_gone(&temp.path().join("child.pid"));
}

#[cfg(unix)]
#[test]
fn successful_step_returns_only_after_descendants_are_gone() {
    let (temp, report) = run_process_tree_step(
        "successful process tree",
        "sleep 60 & printf '%s\\n' \"$!\" > child.pid",
        Duration::from_secs(15),
    );

    assert_eq!(report.outcome, StepOutcome::Passed);
    assert_recorded_process_is_gone(&temp.path().join("child.pid"));
}

#[cfg(unix)]
#[test]
fn isolated_child_finish_is_idempotent() {
    let mut command = Command::new("sh");
    command.args(["-c", "true"]);
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut child = super::process::spawn_isolated_process(&mut command, deadline).unwrap();

    let status = child
        .wait_until(deadline)
        .unwrap()
        .expect("isolated child exits");
    assert!(status.success());
    child.finish().unwrap();
    child.finish().unwrap();
}

#[cfg(unix)]
#[test]
fn concurrent_process_slots_run_without_waiting_for_each_other() {
    let temp = tempfile::tempdir().unwrap();
    let holder_root = temp.path().to_path_buf();
    let holder = std::thread::spawn(move || {
        test_step(
            "process slot holder",
            "sh",
            vec![
                "-c",
                "printf ready > first-ready; while [ ! -f release-first ]; do sleep 0.01; done",
            ],
        )
        .run(
            &holder_root,
            &StepRunConfig {
                index: 4,
                timeout: Duration::from_secs(15),
                log_dir: None,
            },
        )
        .unwrap()
    });
    let ready = temp.path().join("first-ready");
    let readiness_deadline = Instant::now() + Duration::from_secs(15);
    while !ready.is_file() {
        assert!(
            Instant::now() < readiness_deadline,
            "process slot holder did not start"
        );
        std::thread::yield_now();
    }

    let report = test_step(
        "concurrent process slot",
        "sh",
        vec!["-c", "printf ready > second-ready"],
    )
        .run(
            temp.path(),
            &StepRunConfig {
                index: 5,
                timeout: Duration::from_secs(5),
                log_dir: None,
            },
        )
        .unwrap();

    assert_eq!(report.outcome, StepOutcome::Passed);
    assert!(temp.path().join("second-ready").is_file());
    assert!(!holder.is_finished(), "first process exited before release");
    std::fs::write(temp.path().join("release-first"), "release").unwrap();
    assert_eq!(holder.join().unwrap().outcome, StepOutcome::Passed);
}

#[cfg(unix)]
#[test]
fn termination_signals_stop_descendant_processes() {
    const HELPER_ENV: &str = "ACACIA_TEST_SIGNAL_FORWARDING_HELPER";
    const ROOT_ENV: &str = "ACACIA_TEST_SIGNAL_FORWARDING_ROOT";
    const PID_FILE_ENV: &str = "ACACIA_TEST_SIGNAL_FORWARDING_PID_FILE";

    if std::env::var_os(HELPER_ENV).as_deref() == Some(OsStr::new("1")) {
        let root = PathBuf::from(std::env::var_os(ROOT_ENV).expect("helper root"));
        let step = test_step(
            "signal forwarding helper",
            "sh",
            vec![
                "-c",
                "sleep 60 & printf '%s\\n' \"$!\" > \"$ACACIA_TEST_SIGNAL_FORWARDING_PID_FILE\"; wait",
            ],
        );
        let report = step
            .run(
                &root,
                &StepRunConfig {
                    index: 6,
                    timeout: Duration::from_secs(60),
                    log_dir: Some(&root),
                },
            )
            .unwrap();
        panic!("signal-forwarding helper returned instead of terminating: {report:?}");
    }

    for (signal, name) in [
        (libc::SIGHUP, "SIGHUP"),
        (libc::SIGINT, "SIGINT"),
        (libc::SIGQUIT, "SIGQUIT"),
        (libc::SIGTERM, "SIGTERM"),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let pid_file = temp.path().join("child.pid");
        let mut helper = SignalHelperGuard::new(
            Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "tests::termination_signals_stop_descendant_processes",
                    "--nocapture",
                ])
                .env(HELPER_ENV, "1")
                .env(ROOT_ENV, temp.path())
                .env(PID_FILE_ENV, &pid_file)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .unwrap(),
        );
        let readiness_deadline = Instant::now() + Duration::from_secs(10);
        let process_id = loop {
            if let Ok(text) = std::fs::read_to_string(&pid_file) {
                if let Ok(process_id) = text.trim().parse::<i32>() {
                    break process_id;
                }
            }
            if let Some(status) = helper.try_wait().unwrap() {
                helper.mark_reaped();
                panic!("{name} helper exited before its descendant started: {status}");
            }
            assert!(
                Instant::now() < readiness_deadline,
                "{name} helper did not start its descendant"
            );
            std::thread::yield_now();
        };

        // SAFETY: helper is a live child PID owned by this test.
        assert_eq!(unsafe { libc::kill(helper.id() as i32, signal) }, 0);
        let status = helper
            .wait_timeout(Duration::from_secs(5))
            .unwrap()
            .unwrap_or_else(|| panic!("{name} helper did not terminate promptly"));
        helper.mark_reaped();
        assert!(!status.success(), "{name} helper unexpectedly succeeded");

        let cleanup_deadline = Instant::now() + Duration::from_secs(2);
        loop {
            // SAFETY: signal zero only probes the recorded process ID.
            if unsafe { libc::kill(process_id, 0) } != 0 {
                assert_eq!(
                    std::io::Error::last_os_error().raw_os_error(),
                    Some(libc::ESRCH),
                    "{name} descendant probe failed unexpectedly"
                );
                break;
            }
            assert!(
                Instant::now() < cleanup_deadline,
                "{name} left descendant PID {process_id} alive"
            );
            std::thread::yield_now();
        }
    }
}

#[cfg(unix)]
const NESTED_ROLE_ENV: &str = "ACACIA_TEST_NESTED_SESSION_ROLE";
#[cfg(unix)]
const NESTED_MODE_ENV: &str = "ACACIA_TEST_NESTED_SESSION_MODE";
#[cfg(unix)]
const NESTED_PID_FILE_ENV: &str = "ACACIA_TEST_NESTED_SESSION_PID_FILE";

#[cfg(unix)]
fn leak_test_text(value: impl Into<String>) -> &'static str {
    Box::leak(value.into().into_boxed_str())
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
#[test]
fn nested_session_process_helper() {
    let Some(role) = std::env::var_os(NESTED_ROLE_ENV) else {
        return;
    };
    let pid_file = PathBuf::from(std::env::var_os(NESTED_PID_FILE_ENV).expect("nested PID file"));
    if role == OsStr::new("child") {
        std::fs::write(&pid_file, format!("{}\n", std::process::id()))
            .expect("record nested-session PID");
        std::thread::sleep(Duration::from_secs(60));
        return;
    }

    assert_eq!(role, OsStr::new("root"));
    let mut nested = Command::new(std::env::current_exe().unwrap());
    nested
        .args([
            "--exact",
            "tests::nested_session_process_helper",
            "--nocapture",
        ])
        .env(NESTED_ROLE_ENV, "child")
        .env(NESTED_PID_FILE_ENV, &pid_file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    use std::os::unix::process::CommandExt;
    unsafe {
        nested.pre_exec(|| {
            if libc::setsid() == -1 {
                Err(std::io::Error::last_os_error())
            } else {
                Ok(())
            }
        });
    }
    #[allow(clippy::zombie_processes)]
    let _nested = nested.spawn().expect("spawn nested-session child");
    wait_for_file(&pid_file, Duration::from_secs(5));
    match std::env::var(NESTED_MODE_ENV).as_deref() {
        Ok("success") => {}
        Ok("failure") => std::process::exit(7),
        Ok("timeout") => std::thread::sleep(Duration::from_secs(60)),
        mode => panic!("unexpected nested-session mode: {mode:?}"),
    }
}

#[cfg(unix)]
fn nested_session_step(
    temp: &tempfile::TempDir,
    mode: &'static str,
    timeout: Duration,
) -> StepReport {
    let executable = leak_test_text(
        std::env::current_exe()
            .unwrap()
            .into_os_string()
            .into_string()
            .unwrap(),
    );
    let pid_file = temp.path().join(format!("{mode}-nested.pid"));
    let pid_file_text = leak_test_text(pid_file.display().to_string());
    let step = test_step(
        "nested session containment",
        executable,
        vec![
            "--exact",
            "tests::nested_session_process_helper",
            "--nocapture",
        ],
    )
    .with_env(NESTED_ROLE_ENV, "root")
    .with_env(NESTED_MODE_ENV, mode)
    .with_env(NESTED_PID_FILE_ENV, pid_file_text);
    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 7,
                timeout,
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();
    assert_recorded_process_is_gone(&pid_file);
    report
}

#[cfg(unix)]
#[test]
fn nested_sessions_are_contained_on_success_failure_and_timeout() {
    for (mode, timeout, expected) in [
        ("success", Duration::from_secs(5), StepOutcome::Passed),
        (
            "failure",
            Duration::from_secs(5),
            StepOutcome::Failed("exit status 7".to_string()),
        ),
        (
            "timeout",
            Duration::from_secs(1),
            StepOutcome::TimedOut(Duration::from_secs(1)),
        ),
    ] {
        let temp = tempfile::tempdir().unwrap();
        assert_eq!(nested_session_step(&temp, mode, timeout).outcome, expected);
    }
}

#[cfg(unix)]
#[test]
fn isolated_child_drop_cleans_nested_session_during_unwind() {
    let temp = tempfile::tempdir().unwrap();
    let pid_file = temp.path().join("unwind-nested.pid");
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                "tests::nested_session_process_helper",
                "--nocapture",
            ])
            .env(NESTED_ROLE_ENV, "root")
            .env(NESTED_MODE_ENV, "timeout")
            .env(NESTED_PID_FILE_ENV, &pid_file)
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let deadline = Instant::now() + Duration::from_secs(10);
        let _child = super::process::spawn_isolated_process(&mut command, deadline).unwrap();
        wait_for_file(&pid_file, Duration::from_secs(5));
        panic!("exercise IsolatedChild::drop");
    }));
    assert!(result.is_err());
    assert_recorded_process_is_gone(&pid_file);
}

#[cfg(unix)]
#[test]
fn cleanup_proof_is_scoped_to_one_process_group() {
    let mut command = Command::new("sh");
    command.args(["-c", "true"]);
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut child = super::process::spawn_isolated_process(&mut command, deadline).unwrap();
    assert!(child.wait_until(deadline).unwrap().unwrap().success());
    let entered = std::sync::Arc::new(std::sync::Barrier::new(2));
    let release = std::sync::Arc::new(std::sync::Barrier::new(2));
    child.set_cleanup_gate(entered.clone(), release.clone());
    let cleanup = std::thread::spawn(move || child.finish());
    entered.wait();

    let mut concurrent = Command::new("sh");
    concurrent.args(["-c", "true"]);
    let concurrent_deadline = Instant::now() + Duration::from_secs(5);
    let mut concurrent_child =
        super::process::spawn_isolated_process(&mut concurrent, concurrent_deadline).unwrap();
    let concurrent_status = concurrent_child
        .wait_until(concurrent_deadline)
        .unwrap()
        .expect("concurrent process exits");
    concurrent_child.finish().unwrap();

    release.wait();
    cleanup.join().unwrap().unwrap();
    assert!(concurrent_status.success());
}

#[cfg(unix)]
#[test]
fn finishing_one_child_tree_does_not_kill_a_concurrent_sibling_tree() {
    let temp = tempfile::tempdir().unwrap();
    let mut first_command = Command::new("sh");
    first_command.current_dir(temp.path()).args([
        "-c",
        "sleep 60 & printf '%s\\n' \"$!\" > first-child.pid; wait",
    ]);
    let mut second_command = Command::new("sh");
    second_command.current_dir(temp.path()).args([
        "-c",
        "sleep 60 & printf '%s\\n' \"$!\" > second-child.pid; wait",
    ]);
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut first = super::process::spawn_isolated_process(&mut first_command, deadline).unwrap();
    let mut second = super::process::spawn_isolated_process(&mut second_command, deadline).unwrap();
    let first_pid = temp.path().join("first-child.pid");
    let second_pid = temp.path().join("second-child.pid");
    wait_for_file(&first_pid, Duration::from_secs(5));
    wait_for_file(&second_pid, Duration::from_secs(5));

    first.finish().unwrap();
    assert_recorded_process_is_gone(&first_pid);
    let second_process = recorded_process_id(&second_pid);
    // SAFETY: signal zero only probes the recorded sibling process ID.
    assert_eq!(
        unsafe { libc::kill(second_process, 0) },
        0,
        "finishing the first child tree killed its sibling"
    );

    second.finish().unwrap();
    assert_recorded_process_is_gone(&second_pid);
}

#[cfg(unix)]
const CAPTURE_OUTPUT_MODE_ENV: &str = "ACACIA_TEST_CAPTURE_OUTPUT_MODE";

#[cfg(unix)]
fn capture_output_test_command(mode: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "tests::captured_output_is_bounded_and_drains_both_streams",
            "--nocapture",
        ])
        .env(CAPTURE_OUTPUT_MODE_ENV, mode);
    command
}

#[cfg(unix)]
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
        Ok(mode) => panic!("unexpected captured-output helper mode {mode:?}"),
        Err(_) => {}
    }

    let output = super::process::run_captured_command(
        &mut capture_output_test_command("large"),
        None,
        Duration::from_secs(10),
    )
    .unwrap();
    assert!(output.status.success());
    assert!(output.stdout.windows(64).any(|window| window == [b'o'; 64]));
    assert!(output.stderr.windows(64).any(|window| window == [b'e'; 64]));

    let started = Instant::now();
    let error = super::process::run_captured_command(
        &mut capture_output_test_command("hang"),
        None,
        Duration::from_millis(100),
    )
    .unwrap_err();
    assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "captured-output timeout exceeded its cleanup bound"
    );
}
