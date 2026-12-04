use super::*;

const SCOPE: [&str; 8] = [
    "--user",
    "--scope",
    "--quiet",
    "--collect",
    "-p",
    "MemoryMax=8G",
    "-p",
    "MemorySwapMax=0",
];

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
            let probe = fs::read_to_string(root.path().join("scope-args")).unwrap();
            let mut expected = SCOPE.to_vec();
            expected.extend(["--", "true"]);
            assert_eq!(probe.lines().collect::<Vec<_>>(), expected);
            assert!(
                stdout.contains(&format!(
                    "==> Each test process runs in a systemd user scope: {}\n",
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
    // The limit of the cgroup this test, and so the run it starts, is in.
    let limit = fs::read_to_string("/sys/fs/cgroup/memory.max")
        .ok()
        .and_then(|limit| limit.trim().parse::<u64>().ok());
    match limit {
        Some(bytes) => {
            assert_failed_with("bounded by its cgroup", &output, "cargo mutants failed");
            assert!(
                stdout.contains(&format!(
                    "==> No systemd user scope for test processes; this run is bounded by its cgroup's memory \
                     limit, {} MiB\n",
                    bytes / 1_048_576
                )),
                "{stdout}"
            );
            let args = fs::read_to_string(root.path().join("mutants-args")).unwrap();
            assert!(!args.contains("systemd-run"), "{args}");
        }
        None => {
            assert_failed_with(
                "unbounded",
                &output,
                "cannot bound the memory of mutation test processes: `systemd-run --user --scope --quiet --collect \
                 -p MemoryMax=8G -p MemorySwapMax=0` failed (Failed to connect to bus: No medium found), and \
                 /sys/fs/cgroup/memory.max sets no limit",
            );
            assert!(!root.path().join("check-args").exists(), "the baseline ran unbounded");
            assert!(!root.path().join("mutants-args").exists());
        }
    }
}
