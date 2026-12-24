//! A step's timeout bounds its own checks and tests. The seconds in which
//! cargo, MSBuild or a player build builds depend on how warm the build
//! folder is and how loaded the host is, so they do not count toward it.

use super::*;

/// The seconds the step's log says a build went on without counting toward
/// its 10s timeout.
fn build_seconds(log: &Path) -> u64 {
    let log = fs::read_to_string(log).unwrap();
    log.lines()
        .find_map(|line| {
            line.strip_prefix("run-steps: ")?
                .strip_suffix("s of building did not count toward the 10s timeout")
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
        "--only",
        "msbuild",
        "--jobs",
        "3",
        "--log-dir",
        logs.to_str().unwrap(),
    ]);
    assert_exit(&output, 0);
    for (id, least) in [("compile.cold", 10), ("compile.warned", 10), ("compile.msbuild", 20)] {
        assert_step(&output, id, "passed", "");
        let built = build_seconds(&logs.join(format!("{id}.log")));
        assert!(built > least, "{id}: only {built}s of building did not count");
    }
}

#[test]
fn a_build_a_tool_reports_in_its_own_lines_passes_past_the_timeout() {
    let catalog = Catalog::new();
    let logs = catalog.root().join("logs");
    let output = catalog.run(&[
        "check",
        "compile",
        "--only",
        "player",
        "--only",
        "players",
        "--only",
        "sysroot",
        "--jobs",
        "3",
        "--log-dir",
        logs.to_str().unwrap(),
    ]);
    assert_exit(&output, 0);
    for id in ["compile.player", "compile.players", "compile.sysroot"] {
        assert_step(&output, id, "passed", "");
        let built = build_seconds(&logs.join(format!("{id}.log")));
        assert!(built > 10, "{id}: only {built}s of building did not count");
    }
}

#[test]
fn what_runs_after_a_build_ends_counts_toward_the_timeout() {
    let catalog = Catalog::new();
    let output = catalog.run(&[
        "check",
        "compile",
        "--only",
        "tests",
        "--only",
        "vstest",
        "--only",
        "summary",
        "--only",
        "verb",
        "--only",
        "staged",
        "--only",
        "interpreted",
        "--jobs",
        "6",
        "--keep-going",
    ]);
    assert_exit(&output, 1);
    for id in [
        "compile.tests",
        "compile.vstest",
        "compile.summary",
        "compile.verb",
        "compile.staged",
        "compile.interpreted",
    ] {
        assert_step(&output, id, "timed-out", "outlived the 10s timeout)");
    }
}
