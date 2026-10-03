#[cfg(unix)]
const SPAWN_FAILURE_HELPER_ENV: &str = "ACACIA_TEST_SPAWN_FAILURE_HELPER";
#[cfg(unix)]
const SPAWN_FAILURE_READY_ENV: &str = "ACACIA_TEST_SPAWN_FAILURE_READY";

#[cfg(unix)]
#[test]
fn spawn_failure_resets_signal_state() {
    if std::env::var_os(SPAWN_FAILURE_HELPER_ENV).is_some() {
        let mut missing = Command::new("/acacia/definitely/missing/program");
        let error = match super::process::spawn_isolated_process(
            &mut missing,
            Instant::now() + Duration::from_secs(5),
        ) {
            Ok(_) => panic!("missing program unexpectedly spawned"),
            Err(error) => error,
        };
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
                "tests::spawn_failure_resets_signal_state",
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
        unsafe {
            command.pre_exec(move || {
                let descriptor = libc::open(
                    ready.as_ptr(),
                    libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC,
                    0o600,
                );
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
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut child =
            super::process::spawn_isolated_process(&mut command, deadline).expect("finish spawn");
        let error = child
            .wait_until(deadline)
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
                "tests::signal_during_spawn_is_cleaned_after_registration",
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
const CLEANUP_FAILURE_HELPER_ENV: &str = "ACACIA_TEST_CLEANUP_FAILURE_HELPER";

#[cfg(unix)]
#[test]
fn cleanup_failure_is_sticky_and_taints_later_spawns() {
    if std::env::var_os(CLEANUP_FAILURE_HELPER_ENV).is_some() {
        let mut command = Command::new("sh");
        command.args(["-c", "true"]);
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut child = super::process::spawn_isolated_process(&mut command, deadline).unwrap();
        assert!(child.wait_until(deadline).unwrap().unwrap().success());
        child.inject_cleanup_failure();
        let first = child.finish().unwrap_err();
        let second = child.finish().unwrap_err();
        assert_eq!(first.kind(), second.kind());
        assert_eq!(first.to_string(), second.to_string());

        let mut forbidden = Command::new("sh");
        forbidden.args(["-c", "true"]);
        let error = match super::process::spawn_isolated_process(
            &mut forbidden,
            Instant::now() + Duration::from_secs(1),
        ) {
            Ok(_) => panic!("tainted supervisor admitted another command"),
            Err(error) => error,
        };
        assert!(error.to_string().contains("tainted"), "{error}");
        return;
    }

    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "tests::cleanup_failure_is_sticky_and_taints_later_spawns",
            "--nocapture",
        ])
        .env(CLEANUP_FAILURE_HELPER_ENV, "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "cleanup-failure helper failed: {status}");
}

#[cfg(unix)]
const SNAPSHOT_TIMEOUT_ROLE_ENV: &str = "ACACIA_TEST_SNAPSHOT_TIMEOUT_ROLE";

#[cfg(unix)]
fn hanging_snapshot_command() -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .args([
            "--exact",
            "tests::hanging_process_snapshot_is_bounded_and_taints_cleanup",
            "--nocapture",
        ])
        .env(SNAPSHOT_TIMEOUT_ROLE_ENV, "snapshot");
    command
}

#[cfg(unix)]
#[test]
fn hanging_process_snapshot_is_bounded_and_taints_cleanup() {
    match std::env::var(SNAPSHOT_TIMEOUT_ROLE_ENV).as_deref() {
        Ok("snapshot") => {
            std::thread::sleep(Duration::from_secs(60));
            panic!("hanging process snapshot was not terminated");
        }
        Ok("helper") => {
            let mut command = Command::new("sh");
            command.args(["-c", "true"]);
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut child = super::process::spawn_isolated_process(&mut command, deadline).unwrap();
            assert!(child.wait_until(deadline).unwrap().unwrap().success());
            child.set_snapshot_command_factory(hanging_snapshot_command);

            let started = Instant::now();
            let error = child.finish().unwrap_err();
            assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
            assert!(
                started.elapsed() < Duration::from_secs(3),
                "hanging process snapshot exceeded the cleanup bound"
            );

            let mut forbidden = Command::new("sh");
            forbidden.args(["-c", "true"]);
            let error = match super::process::spawn_isolated_process(
                &mut forbidden,
                Instant::now() + Duration::from_secs(1),
            ) {
                Ok(_) => panic!("failed cleanup did not taint the process supervisor"),
                Err(error) => error,
            };
            assert!(error.to_string().contains("tainted"), "{error}");
            return;
        }
        Ok(role) => panic!("unexpected snapshot-timeout role {role:?}"),
        Err(_) => {}
    }

    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "tests::hanging_process_snapshot_is_bounded_and_taints_cleanup",
            "--nocapture",
        ])
        .env(SNAPSHOT_TIMEOUT_ROLE_ENV, "helper")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "snapshot-timeout helper failed: {status}");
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
        let error =
            super::process::run_captured_command(&mut command, None, Duration::from_secs(60))
                .unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::Interrupted);
        panic!("captured helper returned after termination signal");
    }

    let temp = tempfile::tempdir().unwrap();
    let pid_file = temp.path().join("captured-child.pid");
    let mut helper = SignalHelperGuard::new(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::termination_signal_cleans_captured_helper_descendants",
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
        let deadline = Instant::now() + Duration::from_secs(60);
        let mut first =
            super::process::spawn_isolated_process(&mut first_command, deadline).unwrap();
        let mut second =
            super::process::spawn_isolated_process(&mut second_command, deadline).unwrap();

        let first_error = first
            .wait_until(deadline)
            .expect_err("termination signal must interrupt the first process");
        let second_error = second
            .wait_until(deadline)
            .expect_err("termination signal must interrupt the second process");
        assert_eq!(first_error.kind(), std::io::ErrorKind::Interrupted);
        assert_eq!(second_error.kind(), std::io::ErrorKind::Interrupted);
        return;
    }

    let temp = tempfile::tempdir().unwrap();
    let first_pid = temp.path().join("first-child.pid");
    let second_pid = temp.path().join("second-child.pid");
    let mut helper = SignalHelperGuard::new(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "tests::termination_signal_cleans_all_concurrent_process_groups",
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
