use super::*;

fn unprobed() -> Result<(), String> {
    panic!("only a Linux run probes for a scope")
}

fn unread() -> Option<String> {
    panic!("the cgroup limit is read only when no scope can be made")
}

fn no_scope() -> Result<(), String> {
    Err("Failed to connect to user scope bus".to_string())
}

#[test]
fn macos_and_windows_runs_are_uncapped_without_probing() {
    for os in ["macos", "windows"] {
        assert_eq!(decide(os, unprobed, unread), Ok(TestMemory::Uncapped));
    }
    assert_eq!(TestMemory::Uncapped.announcement(), None);
}

#[test]
fn a_linux_run_caps_each_test_process_in_a_scope_when_one_can_be_made() {
    assert_eq!(decide("linux", || Ok(()), unread), Ok(TestMemory::Scope));
    assert_eq!(
        TestMemory::Scope.announcement().unwrap(),
        "==> Each test process runs in a systemd user scope, which ends with it: --user --scope --quiet --collect \
         -p Delegate=yes -p MemoryMax=8G -p MemorySwapMax=0"
    );
}

#[test]
fn without_a_scope_a_finite_cgroup_limit_bounds_the_run() {
    assert_eq!(
        decide("linux", no_scope, || Some("17179869184\n".to_string())),
        Ok(TestMemory::Cgroup(17_179_869_184))
    );
    assert_eq!(
        TestMemory::Cgroup(17_179_869_184).announcement().unwrap(),
        "==> No systemd user scope for test processes; this run is bounded by its cgroup's memory limit, \
         16384 MiB"
    );
}

#[test]
fn without_a_scope_or_a_finite_cgroup_limit_a_linux_run_stops() {
    for (limit, shown) in [
        (Some("max\n".to_string()), "(max)"),
        (Some(String::new()), "()"),
        (None, "(unreadable)"),
    ] {
        let error = decide("linux", no_scope, || limit).unwrap_err();
        assert!(
            error.starts_with(
                "cannot bound the memory of mutation test processes: `systemd-run --user --scope --quiet \
                 --collect -p Delegate=yes -p MemoryMax=8G -p MemorySwapMax=0` failed (Failed to connect to user \
                 scope bus), and /sys/fs/cgroup/memory.max sets no limit "
            ),
            "{error}"
        );
        assert!(
            error.ends_with(&format!("{shown}; a runaway mutant could take the machine's memory")),
            "{error}"
        );
    }
}

#[test]
fn a_run_bounded_without_scopes_is_not_probed_again() {
    assert_eq!(confirmed(false, || panic!("only a run in scopes probes again")), Ok(()));
}

#[test]
fn a_run_in_scopes_is_trusted_only_while_a_scope_still_starts_after_it() {
    assert_eq!(confirmed(true, || Ok(())), Ok(()));
    assert_eq!(
        confirmed(true, no_scope),
        Err(
            "the systemd user scope stopped working during the run: `systemd-run --user --scope --quiet --collect \
             -p Delegate=yes -p MemoryMax=8G -p MemorySwapMax=0` now fails (Failed to connect to user scope bus); \
             a test process that cannot start its scope fails without running and its mutant counts as caught, so \
             this run's outcomes cannot be trusted; rerun it"
                .to_string()
        )
    );
}

#[test]
fn the_runner_starts_each_test_binary_of_the_host_through_the_gate_in_a_capped_scope() {
    assert_eq!(
        runner("x86_64-unknown-linux-gnu", "/opt/acacia dev/acacia-dev-check"),
        [
            "--cargo-test-arg=--config",
            concat!(
                r#"--cargo-test-arg=target.x86_64-unknown-linux-gnu.runner=["systemd-run","--user","--scope","#,
                r#""--quiet","--collect","-p","Delegate=yes","-p","MemoryMax=8G","-p","MemorySwapMax=0","--","#,
                r#""/opt/acacia dev/acacia-dev-check","mutants-runner"]"#
            ),
        ]
    );
}

#[test]
fn cargo_reads_back_a_gate_path_that_needs_quoting() {
    let gate = r#"/tmp/a "quoted" \ path/acacia-dev-check"#;
    let [_, config] = <[String; 2]>::try_from(runner("aarch64-unknown-linux-gnu", gate)).unwrap();
    let config: toml::Table = toml::from_str(config.strip_prefix("--cargo-test-arg=").unwrap()).unwrap();
    let program = &config["target"]["aarch64-unknown-linux-gnu"]["runner"];
    let program: Vec<_> = program
        .as_array()
        .unwrap()
        .iter()
        .map(|arg| arg.as_str().unwrap())
        .collect();
    assert_eq!(program[program.len() - 3..], ["--", gate, "mutants-runner"]);
}

#[test]
fn the_host_is_the_host_line_of_rustc_verbose_version() {
    let version = "rustc 1.99.1 (abc 2026-11-01)\nbinary: rustc\nhost: aarch64-unknown-linux-gnu\nrelease: 1.99.1\n";
    assert_eq!(host_line(version), Some("aarch64-unknown-linux-gnu"));
    assert_eq!(host_line("rustc 1.99.1\nbinary: rustc\n"), None);
}
