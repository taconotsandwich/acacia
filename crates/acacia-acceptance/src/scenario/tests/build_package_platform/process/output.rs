use std::{
    path::Path,
    process::ExitStatus,
    thread,
    time::{Duration, Instant},
};

use crate::{
    bounded_file::read_bounded_nofollow_regular_file, bounded_process::BoundedPipeCapture,
    ScenarioProcessId, ScenarioProcessRegistry,
};

const WORKER_POLL_INTERVAL: Duration = Duration::from_millis(10);
const WORKER_DESCENDANT_EXIT_GRACE: Duration = Duration::from_millis(250);

pub(in crate::scenario::tests::build_package_platform) fn wait_for_worker_exit(
    processes: &mut ScenarioProcessRegistry,
    process: ScenarioProcessId,
    capture: &mut BoundedPipeCapture,
    description: &str,
    timeout: Duration,
) -> Result<ExitStatus, String> {
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| format!("platform-build worker timeout {timeout:?} is too large"))?;
    loop {
        if let Some(error) = capture.poll_issue(description) {
            return Err(error);
        }
        if processes.root_has_exited(process)? {
            let status = processes.wait_for_exit(process, Duration::from_secs(1))?;
            if !wait_for_worker_containment_empty(processes, process, WORKER_DESCENDANT_EXIT_GRACE)?
            {
                return Err(format!(
                    "{description}: worker root exited (success={}, status={status}) while \
                     descendant processes remained after {WORKER_DESCENDANT_EXIT_GRACE:?}; \
                     forced containment termination is required",
                    status.success()
                ));
            }
            return Ok(status);
        }
        let now = Instant::now();
        if now >= deadline {
            return Err(format!(
                "platform-build worker did not exit within {timeout:?}"
            ));
        }
        thread::sleep(WORKER_POLL_INTERVAL.min(deadline.duration_since(now)));
    }
}

fn wait_for_worker_containment_empty(
    processes: &ScenarioProcessRegistry,
    process: ScenarioProcessId,
    timeout: Duration,
) -> Result<bool, String> {
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| format!("platform-build worker drain grace {timeout:?} is too large"))?;
    loop {
        if processes.containment_is_empty(process)? {
            return Ok(true);
        }
        let now = Instant::now();
        if now >= deadline {
            return Ok(false);
        }
        thread::sleep(WORKER_POLL_INTERVAL.min(deadline.duration_since(now)));
    }
}

pub(in crate::scenario::tests::build_package_platform) fn drain_worker_processes(
    processes: &mut ScenarioProcessRegistry,
) -> Result<(), String> {
    let termination = processes.terminate_all();
    let reaping = processes.reap_all();
    let mut failures = termination
        .failures
        .into_iter()
        .chain(reaping.failures)
        .map(|failure| format!("{}: {}", failure.resource, failure.message))
        .collect::<Vec<_>>();
    if !processes.all_reaped() {
        failures.push("platform-build worker containment did not fully drain".to_owned());
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures.join("; "))
    }
}

pub(in crate::scenario::tests::build_package_platform) fn path_entry_exists(
    path: &Path,
) -> Result<bool, String> {
    match path.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("inspect path entry `{}`: {error}", path.display())),
    }
}

pub(in crate::scenario::tests::build_package_platform) fn read_bounded_regular_file(
    path: &Path,
    limit: u64,
    label: &str,
) -> Result<Vec<u8>, String> {
    read_bounded_nofollow_regular_file(path, label, limit, None).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use std::{
        env,
        process::Command,
        thread,
        time::{Duration, Instant},
    };

    use super::*;

    const HELPER_MODE: &str = "ACACIA_C11_PLATFORM_OUTPUT_HELPER_MODE";
    const HELPER_FILTER: &str = "scenario::tests::build_package_platform::process::output::tests::platform_worker_descendant_helper";

    #[test]
    fn worker_descendant_leak_fails_after_any_root_exit_while_cleanup_still_drains_it() {
        assert_worker_descendant_leak("root-success", true);
        assert_worker_descendant_leak("root-failure", false);
    }

    fn assert_worker_descendant_leak(root_mode: &str, expected_success: bool) {
        let mut command = Command::new(env::current_exe().unwrap());
        command
            .args([
                "--exact",
                HELPER_FILTER,
                "--ignored",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(HELPER_MODE, root_mode);
        BoundedPipeCapture::configure(&mut command);
        let mut processes = ScenarioProcessRegistry::default();
        let process = processes
            .spawn("platform-output-descendant-control", &mut command)
            .unwrap();
        let stdout = processes.take_stdout(process).unwrap().unwrap();
        let stderr = processes.take_stderr(process).unwrap().unwrap();
        let mut capture =
            BoundedPipeCapture::from_pipes(stdout, stderr, "platform output control").unwrap();

        let error = wait_for_worker_exit(
            &mut processes,
            process,
            &mut capture,
            "platform output control",
            Duration::from_secs(5),
        )
        .expect_err("a worker root must not leave a live descendant");
        assert!(
            error.contains(&format!(
                "worker root exited (success={expected_success}, status="
            )),
            "{error}"
        );
        assert!(
            error.contains("while descendant processes remained"),
            "{error}"
        );
        assert!(
            error.contains("forced containment termination is required"),
            "{error}"
        );
        let started = Instant::now();
        drain_worker_processes(&mut processes).unwrap();
        let output = capture.finish("platform output control");
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(processes.all_reaped());
        assert!(output.issues.is_empty(), "{:?}", output.issues);
    }

    #[test]
    #[ignore = "subprocess helper selected exactly by its contained parent"]
    #[expect(
        clippy::zombie_processes,
        reason = "the fixture exits without waiting so containment must reap its descendant"
    )]
    fn platform_worker_descendant_helper() {
        match env::var(HELPER_MODE).as_deref() {
            Ok(root_mode @ ("root-success" | "root-failure")) => {
                let fail_root = root_mode == "root-failure";
                Command::new(env::current_exe().unwrap())
                    .args([
                        "--exact",
                        HELPER_FILTER,
                        "--ignored",
                        "--nocapture",
                        "--test-threads=1",
                    ])
                    .env(HELPER_MODE, "descendant")
                    .spawn()
                    .unwrap();
                if fail_root {
                    std::process::exit(23);
                }
            }
            Ok("descendant") => thread::sleep(Duration::from_secs(30)),
            _ => {}
        }
    }

    #[cfg(unix)]
    #[test]
    fn dangling_symlink_counts_as_an_existing_result_entry() {
        use std::os::unix::fs::symlink;

        let root = tempfile::tempdir().unwrap();
        let result = root.path().join("result.json");
        symlink(root.path().join("missing"), &result).unwrap();
        assert!(path_entry_exists(&result).unwrap());
        assert!(read_bounded_regular_file(&result, 32, "result").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn bounded_result_reader_never_follows_a_regular_file_symlink() {
        use std::os::unix::fs::symlink;

        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("target.json");
        let result = root.path().join("result.json");
        std::fs::write(&target, b"{}").unwrap();
        symlink(&target, &result).unwrap();
        let error = read_bounded_regular_file(&result, 32, "result").unwrap_err();
        assert!(error.contains("without following links"), "{error}");
    }

    #[test]
    fn bounded_result_reader_rejects_oversized_files() {
        let root = tempfile::tempdir().unwrap();
        let result = root.path().join("result.json");
        std::fs::write(&result, b"12345").unwrap();
        let error = read_bounded_regular_file(&result, 4, "result").unwrap_err();
        assert!(error.contains("4-byte limit"));
    }
}
