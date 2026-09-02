//! An advisory Miri pass over the single-threaded `acacia-script-rs` suites.
//!
//! `acacia-script-rs` is the one crate that hands a raw script-instance pointer
//! and a world context to the same `extern "C"` thunk, so it is where an
//! aliasing mistake would live. Miri interprets that code and reports the
//! undefined behaviour a native run silently tolerates.
//!
//! The pass is a **report, not a gate**. It prints Miri's own output, counts
//! the undefined-behaviour findings, says whether [`BASELINE_SOURCE`] is among
//! them, and returns success either way. A host that never installed the
//! nightly toolchain prints why and returns success too. Nothing here can turn
//! the verifier red; the value is the diagnostic, and a finding is paid down by
//! the commit that fixes it, not by this one.
//!
//! # What it reports today
//!
//! Nothing. The pinned suites interpret clean: 181 tests pass and Miri prints
//! no `error: Undefined Behavior` at all, under the default Stacked Borrows
//! model (105 seconds) and under `-Zmiri-tree-borrows` (241 seconds) alike.
//! [`BASELINE_SOURCE`] in particular is never named in any diagnostic, so the
//! summary line says the baseline was not seen. The baseline is kept as the
//! thing this pass watches for rather than a thing it found: `invoke` re-fetches
//! a component pointer and then hands it to an `extern "C"` thunk together with
//! a context built over the same world, and if that ever becomes an aliasing
//! violation, this is the pass that says so first. The pinned command runs the
//! default model because it is the stricter of the two and less than half the
//! wall time.
//!
//! # Why the toolchain is named
//!
//! `rust-toolchain.toml` pins the workspace to stable, and Miri only ships on
//! nightly, so every command spells [`TOOLCHAIN`] rather than inheriting the
//! pin. `RUSTUP_TOOLCHAIN` is dropped from the child for the same reason: the
//! `cargo run` that launches this binary sets it to the pinned stable
//! toolchain, and rustup would otherwise resolve the child through it.
//!
//! # Why the suites are pinned
//!
//! [`SUITES`] names the 181 of the crate's 260 library tests that Miri can
//! actually interpret to the end. The other four groups are left out, each for
//! a reason Miri states itself:
//!
//! - `parallel::` rendezvouses real worker threads to prove that two disjoint
//!   declared systems overlap. Thread scheduling is not what this pass
//!   measures, and its counterpart `equivalence::` reaches `crossbeam-epoch`'s
//!   own thread-local list, which Miri rejects inside the dependency
//!   (`internal.rs:549`) rather than anywhere in this workspace.
//! - `__private::` and the crate-root `tests::` read the `linkme` distributed
//!   slice. Miri cannot resolve the linker-generated symbol it is built on
//!   ("unsupported operation: extern static `__start_linkme_SCRIPT_RECORD_BUILDERS`
//!   is not supported by Miri") and aborts the whole interpreter run there.
//! - `registry::` aborts on a finding of its own, in the test-only clone thunk
//!   at `crates/acacia-script-rs/src/tests/registry/thunks.rs:87`. Skipping just
//!   that one test does not recover the suite: the rest still fails under
//!   interpretation, so the suite is out whole.
//!
//! Those exclusions matter beyond their own suites, because Miri aborts the
//! process at the first error it cannot continue past, and an aborting suite
//! takes down every suite libtest would have run after it - here `runners::`,
//! `schedule::`, `storage::` and `teardown::`, the dispatch suites this pass
//! most wants to interpret. Pinning the set that runs is what keeps the pass
//! reaching them. A suite earns its way back in when the reason it is out is
//! gone.

use std::{
    path::Path,
    process::{Command, Output},
};

/// The toolchain every command names. See the module note on why it is spelled
/// rather than inherited.
const TOOLCHAIN: &str = "+nightly";

/// What to install on a host that cannot run the pass.
const INSTALL_HINT: &str = "rustup toolchain install nightly --component miri --component rust-src";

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
    "abi::",
    "access::",
    "application::",
    "attach::",
    "callbacks::",
    "ctx::",
    "fields::",
    "identity::",
    "mask::",
    "runners::",
    "schedule::",
    "storage::",
    "teardown::",
];

/// The source the pinned baseline watches: the exclusive dispatch primitive,
/// which re-fetches the script instance pointer and then hands it to a thunk
/// alongside a context built over the same world.
const BASELINE_SOURCE: &str = "crates/acacia-script-rs/src/invoke.rs";

/// The diagnostic substring the pinned baseline watches. This is how Stacked
/// Borrows, the model [`MIRIFLAGS`] selects, words a pointer whose tag the
/// interpreter no longer holds.
const BASELINE_DIAGNOSTIC: &str = "does not exist in the borrow stack";

/// The header Miri opens every undefined-behaviour report with.
const FINDING: &str = "error: Undefined Behavior";

/// A finished interpretation: everything Miri printed, plus what it means.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Report {
    output: String,
    findings: usize,
    baseline_seen: bool,
}

pub(super) fn miri(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: just miri".to_string());
    }
    let root = super::workspace_root()?;
    report(interpret(&root))
}

/// Print the pass's report and return success. The pass is advisory: findings,
/// a clean run, and a host without the nightly Miri toolchain all report and
/// succeed, so the verifier step that runs it can never turn red.
fn report(run: Result<Report, String>) -> Result<(), String> {
    for line in report_lines(run) {
        println!("{line}");
    }
    Ok(())
}

/// Everything the pass prints: Miri's own output when it ran, the reason it did
/// not otherwise, and a closing summary either way.
fn report_lines(run: Result<Report, String>) -> Vec<String> {
    match run {
        Ok(report) => {
            let mut lines = report.output.lines().map(str::to_owned).collect::<Vec<_>>();
            lines.push(summary_line(&report));
            lines
        }
        Err(reason) => vec![unavailable_line(&reason)],
    }
}

fn summary_line(report: &Report) -> String {
    let baseline = if report.baseline_seen {
        "seen"
    } else {
        "not seen"
    };
    format!(
        "miri: {} undefined-behaviour finding(s) over {} pinned suite(s) of {PACKAGE}; baseline \
         {BASELINE_SOURCE} `{BASELINE_DIAGNOSTIC}` {baseline}; advisory, so this pass reports and \
         never fails",
        report.findings,
        SUITES.len()
    )
}

fn unavailable_line(reason: &str) -> String {
    format!(
        "miri: not run on this host ({reason}); install it with `{INSTALL_HINT}`; advisory, so \
         this pass reports and never fails"
    )
}

/// Interpret the pinned suites, or explain why this host cannot. An `Err` is
/// never a finding: it is the pass declining to run.
fn interpret(root: &Path) -> Result<Report, String> {
    let probe =
        cargo(root, &probe_args()).map_err(|error| format!("miri is unavailable: {error}"))?;
    if !probe.status.success() {
        return Err(format!(
            "cargo {TOOLCHAIN} miri --version failed: {}",
            first_line(&combined(&probe))
        ));
    }
    let run =
        cargo(root, &test_args()).map_err(|error| format!("miri could not start: {error}"))?;
    Ok(read(&combined(&run)))
}

/// What Miri's output says: how many findings it holds, and whether the pinned
/// baseline is one of them. The output is split on the finding header so that
/// the baseline is credited only when one finding names both the source and the
/// diagnostic, never when two unrelated findings happen to mention one each.
fn read(output: &str) -> Report {
    let findings = output.split(FINDING).skip(1).collect::<Vec<_>>();
    Report {
        baseline_seen: findings.iter().any(|finding| {
            finding.contains(BASELINE_SOURCE) && finding.contains(BASELINE_DIAGNOSTIC)
        }),
        findings: findings.len(),
        output: output.to_owned(),
    }
}

fn cargo(root: &Path, args: &[String]) -> Result<Output, String> {
    Command::new("cargo")
        .current_dir(root)
        .args(args)
        .env("MIRIFLAGS", MIRIFLAGS)
        // One interpreted test at a time keeps the run bounded and its report
        // in suite order.
        .env("RUST_TEST_THREADS", "1")
        .env_remove("RUSTUP_TOOLCHAIN")
        .output()
        .map_err(|error| format!("failed to start cargo: {error}"))
}

fn probe_args() -> Vec<String> {
    [TOOLCHAIN, "miri", "--version"]
        .into_iter()
        .map(str::to_owned)
        .collect()
}

fn test_args() -> Vec<String> {
    [TOOLCHAIN, "miri", "test", "-p", PACKAGE, "--lib", "--"]
        .into_iter()
        .chain(SUITES.iter().copied())
        .map(str::to_owned)
        .collect()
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
