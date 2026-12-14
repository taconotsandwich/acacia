//! A step's timeout bounds its own checks and tests. The seconds in which
//! cargo builds depend on how warm the build folder is and how loaded the host
//! is, so they do not count toward it.

use super::*;

/// The seconds the step's log says cargo built without counting toward its
/// 10s timeout.
fn build_seconds(log: &Path) -> u64 {
    let log = fs::read_to_string(log).unwrap();
    log.lines()
        .find_map(|line| {
            line.strip_prefix("run-steps: ")?
                .strip_suffix("s of cargo building did not count toward the 10s timeout")
        })
        .unwrap_or_else(|| panic!("no build time in the log:\n{log}"))
        .parse()
        .unwrap()
}

#[test]
fn a_build_that_outlasts_the_timeout_passes_with_or_without_warnings() {
    let catalog = Catalog::new();
    let logs = catalog.root().join("logs");
    let output = catalog.run(&[
        "check",
        "compile",
        "--only",
        "cold",
        "--only",
        "warned",
        "--jobs",
        "2",
        "--log-dir",
        logs.to_str().unwrap(),
    ]);
    assert_exit(&output, 0);
    assert_step(&output, "compile.cold", "passed", "");
    assert_step(&output, "compile.warned", "passed", "");
    for id in ["compile.cold", "compile.warned"] {
        let built = build_seconds(&logs.join(format!("{id}.log")));
        assert!(built > 10, "{id}: only {built}s of building did not count");
    }
}

#[test]
fn tests_that_run_past_the_timeout_after_a_build_time_out() {
    let catalog = Catalog::new();
    let output = catalog.run(&["check", "compile", "--only", "tests"]);
    assert_exit(&output, 1);
    assert_step(&output, "compile.tests", "timed-out", "outlived the 10s timeout)");
}
