pub(in crate::scenario::tests::build_package_platform) use crate::scenario::process_observation::{
    drain_worker_processes, path_entry_exists, read_bounded_regular_file, wait_for_worker_exit,
};
use acacia_process_supervisor::BoundedPipeCapture;

#[cfg(test)]
mod tests {
    use std::{
        env,
        process::{Command, Stdio},
        thread,
        time::Duration,
    };

    use super::*;
    use crate::ScenarioProcessRegistry;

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
        let measurement = acacia_benchmark_support::MeasurementTimer::start();
        drain_worker_processes(&mut processes).unwrap();
        let output = capture.finish("platform output control");
        measurement.finish(match root_mode {
            "root-success" => "acceptance.platform-output.root-success",
            "root-failure" => "acceptance.platform-output.root-failure",
            _ => unreachable!(),
        });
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
                    .stdin(Stdio::null())
                    .stdout(Stdio::inherit())
                    .stderr(Stdio::inherit())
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
