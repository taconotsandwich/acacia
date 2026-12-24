//! Interpret the listed packages' unsafe-bearing suites with a pinned Miri
//! toolchain, one `cargo miri test` per package. A failed interpreter run,
//! unavailable toolchain, or unsupported operation is reported as incomplete
//! validation. Undefined behavior in any package always fails the run.
//! Linker-generated distributed slices and real-thread rendezvous remain outside
//! this interpreter selection, by suite filter or per-package skip; native
//! integration and parallel tests cover them.
//!
//! Each run's output is passed on as cargo and Miri write it, so the step
//! runner sees cargo build the suites and keeps that time out of the step's
//! timeout, which then bounds the interpretation alone.

use std::{
    path::Path,
    process::{Command, Output},
};

use acacia_dev_support::{
    dev_tools::{INSTALL_HINT, PINS},
    process::run_relayed_command,
};

/// Miri's flags.
///
/// `-Zmiri-disable-isolation` lets the suites read the host clock and
/// environment the way a native run does. `-Zmiri-ignore-leaks` drops the leak
/// check: the suites end holding the registry records and script columns the
/// test harness never tears down, a leak is not undefined behaviour, and left
/// on it buries the aliasing diagnostics this pass exists to surface under
/// dozens of `memory leaked` errors.
const MIRIFLAGS: &str = "-Zmiri-disable-isolation -Zmiri-ignore-leaks";

/// A crate under interpretation and the library tests Miri runs for it.
#[derive(Debug)]
struct Package {
    name: &'static str,
    /// The crate features its suites need.
    features: &'static [&'static str],
    /// The libtest filters naming the suites to interpret; empty runs every
    /// library test.
    suites: &'static [&'static str],
    /// The libtest filters naming tests left out of the selected suites: they
    /// read a linker-generated distributed slice, which Miri cannot interpret.
    skips: &'static [&'static str],
}

/// The crates under interpretation, sorted by name. Every one must pass.
const PACKAGES: &[Package] = &[
    Package {
        name: "acacia-ffi-abi",
        features: &[],
        suites: &[],
        skips: &[],
    },
    Package {
        name: "acacia-script-host",
        features: &[],
        suites: SCRIPT_HOST_SUITES,
        skips: &["registry::tests::linked_registration::"],
    },
    Package {
        name: "acacia-scripting-core",
        features: &["managed"],
        suites: &["ffi::world_ptr::", "script_commands::"],
        skips: &[],
    },
    Package {
        name: "acacia-scripting-ffi",
        features: &[],
        suites: &["systems::teardown::"],
        skips: &[],
    },
];

/// The script dispatch suites of `acacia-script-host`. Sorted, and no entry may
/// name `parallel::`; see the module note for the exclusions and why they are
/// exclusions.
const SCRIPT_HOST_SUITES: &[&str] = &[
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

/// What one package's finished interpretation means.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Report {
    package: &'static str,
    findings: usize,
    success: bool,
    tests: usize,
    unsupported: bool,
}

pub(super) fn miri(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: just prove miri".to_string());
    }
    let root = acacia_dev_support::workspace_root().map_err(|error| error.to_string())?;
    report(interpret(&root))
}

fn report(run: Result<Vec<Report>, String>) -> Result<(), String> {
    let reports = run.map_err(|reason| format!("miri: not run ({reason}); {INSTALL_HINT}"))?;
    let findings: usize = reports.iter().map(|report| report.findings).sum();
    if findings != 0 {
        return Err(format!("miri: {findings} undefined-behavior finding(s)"));
    }
    if let Some(report) = reports.iter().find(|report| report.unsupported) {
        return Err(format!(
            "miri: validation incomplete because the interpreter encountered an unsupported operation in {}",
            report.package
        ));
    }
    if let Some(report) = reports.iter().find(|report| !report.success || report.tests == 0) {
        return Err(format!(
            "miri: the selected suites of {} did not complete successfully",
            report.package
        ));
    }
    let tests: usize = reports.iter().map(|report| report.tests).sum();
    println!(
        "miri: {tests} tests passed across {} packages; no undefined behavior reported",
        reports.len()
    );
    Ok(())
}

fn interpret(root: &Path) -> Result<Vec<Report>, String> {
    let probe = run("cargo", root, &probe_args()).map_err(|error| format!("miri is unavailable: {error}"))?;
    if !probe.status.success() {
        return Err(format!(
            "cargo {} miri --version failed: {}",
            toolchain(),
            first_line(&combined(&probe))
        ));
    }
    let host = run("rustc", root, &host_args()).map_err(|error| format!("miri is unavailable: {error}"))?;
    if !host.status.success() {
        return Err(format!(
            "rustc {} --print host-tuple failed: {}",
            toolchain(),
            first_line(&combined(&host))
        ));
    }
    let (runner, cargo_miri) = runner(&String::from_utf8_lossy(&host.stdout))?;
    PACKAGES
        .iter()
        .map(|package| {
            let run = run_relayed_command(
                command("cargo", root, &test_args(package)).env(&runner, &cargo_miri),
                None,
            )
            .map_err(|error| format!("miri could not run cargo: {error}"))?;
            Ok(read(package.name, &combined(&run), run.status.success()))
        })
        .collect()
}

fn read(package: &'static str, output: &str, success: bool) -> Report {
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
        package,
        findings: output.matches(FINDING).count(),
        success,
        tests,
        unsupported: output.contains("unsupported operation"),
    }
}

fn run(program: &str, root: &Path, args: &[String]) -> Result<Output, String> {
    command(program, root, args)
        .output()
        .map_err(|error| format!("failed to start {program}: {error}"))
}

fn command(program: &str, root: &Path, args: &[String]) -> Command {
    let mut command = Command::new(program);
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
        // Miri cannot run under a compiler wrapper such as the workspace's
        // sccache; it ignores one with a warning. Empty overrides the config.
        .env("RUSTC_WRAPPER", "")
        // cargo-miri cannot read rustc argfiles. Per-unit dependency paths
        // can exceed the Windows command line limit, so use shared deps paths.
        .env("CARGO_UNSTABLE_BUILD_DIR_NEW_LAYOUT", "false")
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

/// Asks the pinned compiler for its sysroot and host, one per line.
fn host_args() -> Vec<String> {
    [toolchain().as_str(), "--print", "sysroot", "--print", "host-tuple"]
        .map(str::to_owned)
        .to_vec()
}

/// The runner variable and value that run each interpreted test through
/// cargo-miri, from what [`host_args`] prints.
///
/// cargo-miri builds a stub in place of each test binary and interprets it
/// through a `target.'cfg(all())'` runner, but Cargo prefers a runner set for
/// the host triple, such as the macOS `stable-exec`, over any cfg one, and
/// that runner would exec the stub. The host triple's runner variable beats
/// both.
fn runner(host: &str) -> Result<(String, String), String> {
    let mut lines = host.lines();
    let (Some(sysroot), Some(tuple)) = (lines.next(), lines.next()) else {
        return Err(format!("rustc {} printed no sysroot and host", toolchain()));
    };
    let variable = format!("CARGO_TARGET_{}_RUNNER", tuple.to_uppercase().replace(['-', '.'], "_"));
    let cargo_miri = Path::new(sysroot)
        .join("bin")
        .join(format!("cargo-miri{}", std::env::consts::EXE_SUFFIX));
    Ok((variable, format!("{} runner", cargo_miri.display())))
}

fn test_args(package: &Package) -> Vec<String> {
    let mut args = vec![toolchain()];
    args.extend(["miri", "test", "-p", package.name].map(str::to_owned));
    for &feature in package.features {
        args.extend(["--features", feature].map(str::to_owned));
    }
    args.extend(["--lib", "--"].map(str::to_owned));
    for &skip in package.skips {
        args.extend(["--skip", skip].map(str::to_owned));
    }
    args.extend(package.suites.iter().copied().map(str::to_owned));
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
