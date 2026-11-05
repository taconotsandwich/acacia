//! Interpret the supported script dispatch suites with a pinned Miri toolchain.
//! A failed interpreter run, unavailable toolchain, or unsupported operation is
//! reported as incomplete validation. Undefined behavior always fails the run.
//! Linker-generated distributed slices and real-thread rendezvous remain outside
//! this interpreter selection; native integration and parallel tests cover them.

use std::{
    path::Path,
    process::{Command, Output},
};

use acacia_dev_support::dev_tools::{INSTALL_HINT, PINS};

/// The crate under interpretation.
const PACKAGE: &str = "acacia-script-rs";

/// Miri's flags.
///
/// `-Zmiri-disable-isolation` lets the suites read the host clock and
/// environment the way a native run does. `-Zmiri-ignore-leaks` drops the leak
/// check: the suites end holding the registry records and script columns the
/// test harness never tears down, a leak is not undefined behaviour, and left
/// on it buries the aliasing diagnostics this pass exists to surface under
/// dozens of `memory leaked` errors.
const MIRIFLAGS: &str = "-Zmiri-disable-isolation -Zmiri-ignore-leaks";

/// The libtest filters naming the suites Miri interprets. Sorted, and no entry
/// may name `parallel::`; see the module note for the exclusions and why they
/// are exclusions.
const SUITES: &[&str] = &[
    "access::",
    "application::",
    "attach::",
    "callbacks::",
    "ctx::",
    "fields::",
    "identity::",
    "mask::",
    "registry::",
    "runners::",
    "schedule::",
    "soundness::",
    "storage::",
    "teardown::",
];

/// The header Miri opens every undefined-behaviour report with.
const FINDING: &str = "error: Undefined Behavior";

/// A finished interpretation: everything Miri printed, plus what it means.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Report {
    output: String,
    findings: usize,
    success: bool,
    tests: usize,
    unsupported: bool,
}

pub(super) fn miri(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: just miri".to_string());
    }
    let root = acacia_dev_support::workspace_root()?;
    report(interpret(&root))
}

fn report(run: Result<Report, String>) -> Result<(), String> {
    let report = run.map_err(|reason| format!("miri: not run ({reason}); {INSTALL_HINT}"))?;
    print!("{}", report.output);
    if report.findings != 0 {
        return Err(format!(
            "miri: {} undefined-behavior finding(s)",
            report.findings
        ));
    }
    if report.unsupported {
        return Err("miri: validation incomplete because the interpreter encountered an unsupported operation".to_owned());
    }
    if !report.success || report.tests == 0 {
        return Err("miri: selected suites did not complete successfully".to_owned());
    }
    println!(
        "miri: {} tests passed across the selected suites; no undefined behavior reported",
        report.tests
    );
    Ok(())
}

fn interpret(root: &Path) -> Result<Report, String> {
    let probe =
        cargo(root, &probe_args()).map_err(|error| format!("miri is unavailable: {error}"))?;
    if !probe.status.success() {
        return Err(format!(
            "cargo {} miri --version failed: {}",
            toolchain(),
            first_line(&combined(&probe))
        ));
    }
    let run =
        cargo(root, &test_args()).map_err(|error| format!("miri could not start: {error}"))?;
    Ok(read(&combined(&run), run.status.success()))
}

fn read(output: &str, success: bool) -> Report {
    let tests = output
        .lines()
        .filter_map(|line| {
            line.strip_prefix("test result: ok. ")?
                .split_whitespace()
                .next()?
                .parse::<usize>()
                .ok()
        })
        .sum();
    Report {
        findings: output.matches(FINDING).count(),
        success,
        tests,
        unsupported: output.contains("unsupported operation"),
        output: output.to_owned(),
    }
}

fn cargo(root: &Path, args: &[String]) -> Result<Output, String> {
    cargo_command(root, args)
        .output()
        .map_err(|error| format!("failed to start cargo: {error}"))
}

fn cargo_command(root: &Path, args: &[String]) -> Command {
    let mut command = Command::new("cargo");
    command
        .current_dir(root)
        .args(args)
        .env("MIRIFLAGS", MIRIFLAGS)
        // One interpreted test at a time keeps the run bounded and its report
        // in suite order.
        .env("RUST_TEST_THREADS", "1")
        // rustup installs a missing `+<pin>` toolchain unless auto-install is
        // off; a missing nightly must be reported instead.
        .env("RUSTUP_AUTO_INSTALL", "0")
        .env_remove("RUSTUP_TOOLCHAIN")
        // Miri cannot run under a compiler wrapper such as the image's
        // sccache; it ignores one with a warning.
        .env_remove("RUSTC_WRAPPER")
        // Miri ignores the dev profile's opt-level with a warning; native
        // builds keep it.
        .env("CARGO_PROFILE_DEV_OPT_LEVEL", "0");
    command
}

/// The toolchain every command names. See the module note on why it is spelled
/// rather than inherited.
fn toolchain() -> String {
    format!("+{}", PINS.miri_toolchain)
}

fn probe_args() -> Vec<String> {
    vec![toolchain(), "miri".to_owned(), "--version".to_owned()]
}

fn test_args() -> Vec<String> {
    let mut args = vec![toolchain()];
    args.extend(
        ["miri", "test", "-p", PACKAGE, "--lib", "--"]
            .into_iter()
            .chain(SUITES.iter().copied())
            .map(str::to_owned),
    );
    args
}

fn combined(output: &Output) -> String {
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    text
}

fn first_line(text: &str) -> String {
    text.lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("no output")
        .to_owned()
}

#[cfg(test)]
#[path = "tests/miri/mod.rs"]
mod tests;
