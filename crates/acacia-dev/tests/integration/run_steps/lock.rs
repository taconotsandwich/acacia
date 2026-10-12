//! Under `--jobs` a step's cargo can wait for a file lock that another step's
//! build holds. Those seconds do not count toward the step's timeout; its own
//! work does. lock.holder stands for the build holding the lock for 14s.

use super::*;

#[test]
fn a_step_that_waits_for_cargo_s_lock_past_its_timeout_passes() {
    let catalog = Catalog::new();
    let logs = catalog.root().join("logs");
    let output = catalog.run(&[
        "check",
        "lock",
        "--only",
        "holder",
        "--only",
        "waiter",
        "--jobs",
        "2",
        "--log-dir",
        logs.to_str().unwrap(),
    ]);
    assert_exit(&output, 0);
    assert_step(&output, "lock.holder", "passed", "");
    assert_step(&output, "lock.waiter", "passed", "");
    let log = fs::read_to_string(logs.join("lock.waiter.log")).unwrap();
    let waited = log
        .lines()
        .find_map(|line| {
            line.strip_prefix("run-steps: ")?.strip_suffix(
                "s waiting for a cargo file lock did not count toward the 10s timeout",
            )
        })
        .unwrap_or_else(|| panic!("no lock wait in the log:\n{log}"));
    let waited = waited.parse::<u64>().unwrap();
    assert!(
        waited > 10,
        "only {waited}s of waiting did not count:\n{log}"
    );
}

#[test]
fn a_step_that_waited_for_cargo_s_lock_times_out_on_its_own_work() {
    let catalog = Catalog::new();
    let output = catalog.run(&[
        "check", "lock", "--only", "holder", "--only", "worker", "--jobs", "2",
    ]);
    assert_exit(&output, 1);
    assert_step(&output, "lock.holder", "passed", "");
    assert_step(
        &output,
        "lock.worker",
        "timed-out",
        "outlived the 10s timeout)",
    );
}
