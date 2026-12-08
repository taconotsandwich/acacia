use super::*;

#[test]
fn each_test_process_runs_in_a_capped_scope_probed_once_before_the_baseline() {
    for scope in [&["package", "mutation-diff-fixture"][..], &["sweep"]] {
        let root = repository();
        let output = fake_cargo_run(root.path(), scope);
        assert_failed_with(scope[0], &output, "cargo mutants failed");
        let args = fs::read_to_string(root.path().join("mutants-args")).unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        if cfg!(target_os = "linux") {
            let runner = scope_runner();
            assert!(
                args.lines()
                    .collect::<Vec<_>>()
                    .windows(runner.len())
                    .any(|window| window == runner),
                "{args}"
            );
            // The probe runs `true` through the runner, as each test binary.
            let probe = fs::read_to_string(root.path().join("scope-args")).unwrap();
            let mut expected = runner_program();
            expected.remove(0);
            expected.push("true".to_string());
            assert_eq!(probe.lines().collect::<Vec<_>>(), expected);
            assert!(
                stdout.contains(&format!(
                    "==> Each test process runs in a systemd user scope, which ends with it: {}\n",
                    SCOPE.join(" ")
                )),
                "{stdout}"
            );
        } else {
            assert!(!root.path().join("scope-args").exists());
            assert!(!args.contains("systemd-run"), "{args}");
            assert!(!stdout.contains("systemd"), "{stdout}");
        }
    }
}

#[test]
fn without_a_scope_a_run_is_bounded_by_its_cgroup_or_stops_before_its_baseline() {
    let root = repository();
    fs::write(root.path().join("no-scope"), "").unwrap();
    let output = fake_cargo_run(root.path(), &["package", "mutation-diff-fixture"]);
    let stdout = String::from_utf8_lossy(&output.stdout);
    if !cfg!(target_os = "linux") {
        assert!(!root.path().join("scope-args").exists());
        assert!(!stdout.contains("systemd"), "{stdout}");
        return;
    }
    assert!(root.path().join("scope-args").is_file(), "no scope was probed");
    assert_bounded_without_a_scope(root.path(), &output, "Failed to connect to bus: No medium found");
}

#[test]
fn a_run_whose_scope_stops_working_while_cargo_mutants_runs_is_refused() {
    let run = |lose_scope: bool| {
        let root = repository();
        fs::write(root.path().join("outcomes.json"), report([3, 0, 0, 0], &[])).unwrap();
        fs::write(root.path().join("exit-status"), "0").unwrap();
        if lose_scope {
            fs::write(root.path().join("lose-scope"), "").unwrap();
        }
        fake_cargo_run(root.path(), &["package", "mutation-diff-fixture"])
    };
    let kept = run(false);
    assert!(kept.status.success(), "{}", String::from_utf8_lossy(&kept.stderr));
    let lost = run(true);
    if !cfg!(target_os = "linux") {
        assert!(lost.status.success(), "{}", String::from_utf8_lossy(&lost.stderr));
        return;
    }
    assert_failed_with(
        "scope lost",
        &lost,
        &format!(
            "the systemd user scope stopped working during the run: `systemd-run {}` now fails (Failed to connect \
             to bus: No medium found); ",
            SCOPE.join(" ")
        ),
    );
    let stdout = String::from_utf8_lossy(&lost.stdout);
    assert!(!stdout.contains("==> Mutation outcomes"), "{stdout}");
}

/// Asserts that a Linux `package` run of `root` that could make no scope,
/// as `systemd-run` reported with a message starting with `failure`, is
/// bounded by the memory limit of the cgroup it runs in, the one this test
/// runs in, or stops before its baseline when that sets none.
#[track_caller]
pub(super) fn assert_bounded_without_a_scope(root: &Path, output: &Output, failure: &str) {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let limit = fs::read_to_string("/sys/fs/cgroup/memory.max")
        .ok()
        .and_then(|limit| limit.trim().parse::<u64>().ok());
    match limit {
        Some(bytes) => {
            assert_failed_with("bounded by its cgroup", output, "cargo mutants failed");
            assert!(
                stdout.contains(&format!(
                    "==> No systemd user scope for test processes; this run is bounded by its cgroup's memory \
                     limit, {} MiB\n",
                    bytes / 1_048_576
                )),
                "{stdout}"
            );
            let args = fs::read_to_string(root.join("mutants-args")).unwrap();
            assert!(!args.contains("systemd-run"), "{args}");
        }
        None => {
            assert_failed_with(
                "unbounded",
                output,
                &format!(
                    "cannot bound the memory of mutation test processes: `systemd-run {}` failed ({failure}",
                    SCOPE.join(" ")
                ),
            );
            assert_failed_with("unbounded", output, "), and /sys/fs/cgroup/memory.max sets no limit");
            assert!(!root.join("check-args").exists(), "the baseline ran unbounded");
            assert!(!root.join("mutants-args").exists());
        }
    }
}
