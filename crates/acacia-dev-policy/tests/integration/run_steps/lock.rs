//! Under `--jobs` a step's cargo can wait for a file lock that another step's
//! build holds. Those seconds do not count toward the step's timeout; its own
//! work does. lock.holder stands for the build holding the lock for 14s.

use super::*;

/// The seconds the step's log says did not count toward its 10s timeout.
fn lock_wait(log: &Path) -> u64 {
    let log = fs::read_to_string(log).unwrap();
    log.lines()
        .find_map(|line| {
            line.strip_prefix("run-steps: ")?
                .strip_suffix("s waiting for a cargo file lock did not count toward the 10s timeout")
        })
        .unwrap_or_else(|| panic!("no lock wait in the log:\n{log}"))
        .parse()
        .unwrap()
}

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
    let waited = lock_wait(&logs.join("lock.waiter.log"));
    assert!(waited > 10, "only {waited}s of waiting did not count");
    let steps_json: Value = serde_json::from_str(&fs::read_to_string(logs.join("steps.json")).unwrap()).unwrap();
    let waiter = steps_json["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["id"] == "lock.waiter")
        .unwrap();
    assert!(waiter["lock_wait_seconds"].as_u64().unwrap() > 10, "{waiter}");
}

#[test]
fn a_step_that_waited_for_cargo_s_lock_times_out_on_its_own_work() {
    let catalog = Catalog::new();
    let output = catalog.run(&["check", "lock", "--only", "holder", "--only", "worker", "--jobs", "2"]);
    assert_exit(&output, 1);
    assert_step(&output, "lock.holder", "passed", "");
    assert_step(&output, "lock.worker", "timed-out", "outlived the 10s timeout)");
}

/// probe::cargo stands for `cargo run` of a probe: its log ends with cargo's
/// status lines and no message of the probe's own.
#[test]
fn a_probe_s_wait_for_cargo_s_lock_and_its_status_lines_stay_out_of_its_step() {
    let catalog = Catalog::new();
    let logs = catalog.root().join("logs");
    let output = catalog.run(&[
        "check",
        "lock",
        "--only",
        "holder",
        "--only",
        "probed",
        "--jobs",
        "2",
        "--log-dir",
        logs.to_str().unwrap(),
    ]);
    assert_exit(&output, 1);
    assert_step(&output, "lock.holder", "passed", "");
    assert_step(&output, "lock.probed", "failed", "exit 3)");
    let waited = lock_wait(&logs.join("lock.probed.log"));
    assert!(waited > 10, "only {waited}s of waiting did not count");
}
