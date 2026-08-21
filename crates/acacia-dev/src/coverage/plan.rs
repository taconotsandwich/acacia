use std::{
    path::{Path, PathBuf},
    process::Command,
};

use crate::exit_status_label;

use super::CoverageOptions;

// The ordered `cargo llvm-cov` invocations for the Rust coverage path, built as
// data so the target-dir isolation is testable before anything spawns. Every
// command runs with CARGO_TARGET_DIR pinned to a dedicated `target/coverage`, so
// the instrumented builds and `llvm-cov clean` here can never wipe or chill the
// shared `./target` caches the verify gate keeps warm.
pub(super) struct RustCoveragePlan {
    target_dir: PathBuf,
    pub(super) clean: Vec<String>,
    pub(super) measure: Vec<String>,
    pub(super) lcov: Vec<String>,
    pub(super) summary: Vec<String>,
    pub(super) html: Option<Vec<String>>,
}

impl RustCoveragePlan {
    pub(super) fn new(root: &Path, rust_out: &Path, options: &CoverageOptions) -> Self {
        let scope = match &options.rust_package {
            Some(package) => vec!["--package".to_string(), package.clone()],
            None => vec!["--workspace".to_string()],
        };
        // Coverage is a measurement tool, not a test gate: the verify tiers own the
        // test gates, and the workspace carries known-red suites tracked as debt.
        // Without --ignore-run-fail, cargo-llvm-cov aborts on the first failing suite
        // and never reports, so measurement would die before producing a number.
        let mut measure = vec![
            "llvm-cov".to_string(),
            "--no-report".to_string(),
            "--ignore-run-fail".to_string(),
        ];
        measure.extend(scope);
        let html = options
            .emit_html
            .then(|| report_args(&["--html", "--output-dir"], &rust_out.join("html")));
        Self {
            // target/coverage sits inside the gitignored, `cargo clean`-swept target
            // tree, yet apart from the shared `./target` the gate keeps warm.
            target_dir: root.join("target").join("coverage"),
            clean: vec![
                "llvm-cov".to_string(),
                "clean".to_string(),
                "--workspace".to_string(),
            ],
            measure,
            lcov: report_args(&["--lcov", "--output-path"], &rust_out.join("lcov.info")),
            summary: report_args(&["--summary-only"], Path::new("")),
            html,
        }
    }

    // Build a `cargo` invocation for this plan, pinned to the isolated coverage
    // target dir so cargo-llvm-cov keeps its instrumented artifacts and profraw
    // data out of `./target`.
    fn cargo(&self, root: &Path, args: &[String]) -> Command {
        let mut command = Command::new("cargo");
        command
            .current_dir(root)
            .env("CARGO_TARGET_DIR", &self.target_dir)
            .args(args);
        command
    }

    pub(super) fn status(&self, root: &Path, args: &[String]) -> Result<(), String> {
        let status = self
            .cargo(root, args)
            .status()
            .map_err(|err| format!("failed to start cargo: {err}"))?;
        if status.success() {
            Ok(())
        } else {
            Err(format!(
                "cargo {} failed with {}",
                args.join(" "),
                exit_status_label(status)
            ))
        }
    }

    pub(super) fn capture(&self, root: &Path, args: &[String]) -> Result<Vec<u8>, String> {
        let output = self
            .cargo(root, args)
            .output()
            .map_err(|err| format!("failed to start cargo: {err}"))?;
        if output.status.success() {
            Ok(output.stdout)
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr);
            Err(format!(
                "cargo {} failed with {}{}{}",
                args.join(" "),
                exit_status_label(output.status),
                if stderr.trim().is_empty() { "" } else { ": " },
                stderr.trim()
            ))
        }
    }
}

// Build a `cargo llvm-cov report` argument vector sharing the ignore-filename
// filter, then append `tail` flags. A flag paired with an output path takes the
// non-empty `path` as its value; `--summary-only` passes an empty `path`.
fn report_args(tail: &[&str], path: &Path) -> Vec<String> {
    let mut args = vec![
        "llvm-cov".to_string(),
        "report".to_string(),
        // A test binary killed before it flushes its profile leaves a truncated
        // .profraw, and llvm-profdata defaults to failing the whole merge on the
        // first unreadable input: one dead binary out of a thousand then reports
        // "no profile can be merged" and no number comes out at all. The measure
        // step already accepts that suites die (--ignore-run-fail), so the merge
        // has to survive it too; fail only when NO profile can be read.
        "--failure-mode".to_string(),
        "all".to_string(),
        "--ignore-filename-regex".to_string(),
        COVERAGE_IGNORE_REGEX.to_string(),
    ];
    for flag in tail {
        args.push((*flag).to_string());
    }
    if !path.as_os_str().is_empty() {
        args.push(path.display().to_string());
    }
    args
}

const COVERAGE_IGNORE_REGEX: &str = "(bindings/output/|crates/acacia-bindgen/|-derive/|/tests?/)";

#[cfg(test)]
#[path = "../tests/coverage/plan/mod.rs"]
mod tests;
