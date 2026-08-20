use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};

use crate::{exit_status_label, require_tool_in_path, run_status, workspace_root};

// Committed whole-percent floor for whole-workspace Rust line coverage, enforced by
// `just coverage --check`. This is a ratchet: raise it as real coverage rises, and
// never lower it. A run below the floor means a coverage regression to fix, not a
// number to relax.
//
// Re-baselined once test code moved under `src/tests/`, which the ignore regex below
// excludes: the instrumented denominator fell 496,400 -> 425,026 lines and the measured
// whole-workspace figure fell 70.71% -> 66.19%. The excluded lines were near-fully
// covered, so dropping them lowers the average while no engine line lost a test.
const COVERAGE_FLOOR_PCT: u32 = 66;
const COVERAGE_VALUE_OPTIONS: &[&str] = &["-p", "--package"];

pub(crate) fn coverage(args: Vec<String>) -> Result<(), String> {
    let options = CoverageOptions::parse(args)?;
    if options.help {
        print_coverage_help();
        return Ok(());
    }
    let root = workspace_root()?;
    let coverage_dir = root.join("coverage");
    if options.run_rust {
        run_rust_coverage(&root, &coverage_dir, &options)?;
    }
    if options.run_dotnet {
        run_dotnet_coverage(&root, &coverage_dir)?;
    }
    if options.open_html {
        let index = coverage_dir.join("rust/html/index.html");
        if index.is_file() {
            open_path_best_effort(&index);
        }
    }
    println!();
    println!(
        "==> Coverage complete. Reports in: {}",
        coverage_dir.display()
    );
    Ok(())
}

#[derive(Debug, clap::Parser)]
#[command(
    disable_help_flag = true,
    disable_version_flag = true,
    args_override_self = true,
    color = clap::ColorChoice::Never
)]
struct CoverageOptions {
    #[arg(skip)]
    run_rust: bool,
    #[arg(skip)]
    run_dotnet: bool,
    #[arg(long = "html")]
    emit_html: bool,
    #[arg(long = "open")]
    open_html: bool,
    #[arg(short = 'p', long = "package")]
    rust_package: Option<String>,
    #[arg(long)]
    check: bool,
    #[arg(long)]
    help: bool,
    #[arg(long)]
    rust_only: bool,
    #[arg(long)]
    dotnet_only: bool,
}

impl Default for CoverageOptions {
    fn default() -> Self {
        Self {
            run_rust: true,
            run_dotnet: true,
            emit_html: false,
            open_html: false,
            rust_package: None,
            check: false,
            help: false,
            rust_only: false,
            dotnet_only: false,
        }
    }
}

impl CoverageOptions {
    fn parse(args: Vec<String>) -> Result<Self, String> {
        reject_attached_coverage_package_values(&args)?;
        let clap_args = crate::prepare_help_alias_args("coverage", &args, COVERAGE_VALUE_OPTIONS)?;
        let mut options = acacia_dev_bundle::parse_clap::<Self>("coverage", &clap_args)?;
        options.run_rust = !options.dotnet_only;
        options.run_dotnet = !options.rust_only;
        options.emit_html |= options.open_html;
        if options.check {
            // The floor is defined on the whole Rust workspace, so --check is
            // rust-only and cannot be narrowed or swapped to the C# side.
            if options.rust_package.is_some() {
                return Err(
                    "--check enforces the whole Rust workspace floor; remove --package".to_string(),
                );
            }
            if !options.run_rust {
                return Err(
                    "--check enforces the Rust workspace floor; it cannot combine with --dotnet-only"
                        .to_string(),
                );
            }
            options.run_dotnet = false;
        }
        Ok(options)
    }
}

fn reject_attached_coverage_package_values(args: &[String]) -> Result<(), String> {
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if COVERAGE_VALUE_OPTIONS.contains(&arg.as_str()) {
            args.next();
        } else if arg.starts_with("--package=") || (arg.starts_with("-p") && arg != "-p") {
            return Err(format!("unknown coverage option '{arg}'"));
        }
    }
    Ok(())
}

fn print_coverage_help() {
    println!("Usage: just coverage [options]");
    println!();
    println!("Measures test coverage for the Rust workspace and the C# test projects.");
    println!("Report-only without --check: the command never fails because coverage is low.");
    println!("With --check it fails when workspace line coverage drops below the committed floor.");
    println!();
    println!("Options:");
    println!("  --rust-only        Only run Rust (cargo-llvm-cov) coverage.");
    println!("  --dotnet-only      Only run C# (coverlet) coverage.");
    println!("  --check            Rust-only; fail if workspace line coverage is below the floor.");
    println!("  -p, --package <c>  Limit Rust coverage to one crate (e.g. acacia-node).");
    println!("  --html             Also emit an HTML report (Rust) for local browsing.");
    println!("  --open             Open the Rust HTML report when done (implies --html).");
    println!("  -h, --help         Show this help.");
}

fn run_rust_coverage(
    root: &Path,
    coverage_dir: &Path,
    options: &CoverageOptions,
) -> Result<(), String> {
    require_tool_in_path("cargo-llvm-cov")?;
    println!();
    println!("==> Rust coverage (cargo-llvm-cov)");
    let rust_out = coverage_dir.join("rust");
    fs::create_dir_all(&rust_out).map_err(|err| format!("create {}: {err}", rust_out.display()))?;
    let plan = RustCoveragePlan::new(root, &rust_out, options);
    plan.status(root, &plan.clean)?;
    plan.status(root, &plan.measure)?;
    plan.status(root, &plan.lcov)?;
    let summary = plan.capture(root, &plan.summary)?;
    std::io::stdout()
        .write_all(&summary)
        .map_err(|err| format!("write coverage summary to stdout: {err}"))?;
    fs::write(rust_out.join("summary.txt"), &summary)
        .map_err(|err| format!("write rust coverage summary: {err}"))?;
    if options.check {
        let summary_text = String::from_utf8_lossy(&summary);
        let measured = enforce_coverage_floor(&summary_text, COVERAGE_FLOOR_PCT)?;
        println!();
        println!(
            "==> Coverage floor OK: line coverage {measured:.2}% >= floor {COVERAGE_FLOOR_PCT}%"
        );
    }
    if let Some(html) = &plan.html {
        plan.status(root, html)?;
        println!(
            "HTML report: {}",
            rust_out.join("html/index.html").display()
        );
    }
    Ok(())
}

// The ordered `cargo llvm-cov` invocations for the Rust coverage path, built as
// data so the target-dir isolation is testable before anything spawns. Every
// command runs with CARGO_TARGET_DIR pinned to a dedicated `target/coverage`, so
// the instrumented builds and `llvm-cov clean` here can never wipe or chill the
// shared `./target` caches the verify gate keeps warm.
struct RustCoveragePlan {
    target_dir: PathBuf,
    clean: Vec<String>,
    measure: Vec<String>,
    lcov: Vec<String>,
    summary: Vec<String>,
    html: Option<Vec<String>>,
}

impl RustCoveragePlan {
    fn new(root: &Path, rust_out: &Path, options: &CoverageOptions) -> Self {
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

    fn status(&self, root: &Path, args: &[String]) -> Result<(), String> {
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

    fn capture(&self, root: &Path, args: &[String]) -> Result<Vec<u8>, String> {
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

// Column index of the line-coverage percent in the TOTAL row of
// `cargo llvm-cov report --summary-only`, which is whitespace-separated as:
//   TOTAL, regions, missed regions, region%, functions, missed functions,
//   function%, lines, missed lines, LINE% (index 9), then optional branch columns.
const TOTAL_LINE_COVERAGE_FIELD: usize = 9;

/// Parse the whole-workspace line-coverage percent from the `TOTAL` row of a
/// `cargo llvm-cov report --summary-only` text block. Returns the percent as an
/// `f64` (e.g. `71.32`). Any shape that does not match the documented column
/// layout is an error naming what was expected.
fn parse_total_line_coverage(summary: &str) -> Result<f64, String> {
    let total = summary
        .lines()
        .find(|line| line.trim_start().starts_with("TOTAL"))
        .ok_or_else(|| {
            "coverage summary has no TOTAL row to read line coverage from".to_string()
        })?;
    let fields: Vec<&str> = total.split_whitespace().collect();
    let raw = fields.get(TOTAL_LINE_COVERAGE_FIELD).ok_or_else(|| {
        format!(
            "coverage TOTAL row has {} fields, expected line coverage in column {}",
            fields.len(),
            TOTAL_LINE_COVERAGE_FIELD + 1
        )
    })?;
    let digits = raw.strip_suffix('%').ok_or_else(|| {
        format!("coverage TOTAL line-coverage field '{raw}' did not end with '%'")
    })?;
    digits
        .parse::<f64>()
        .map_err(|err| format!("coverage TOTAL line-coverage field '{raw}' is not a number: {err}"))
}

/// Read the measured line coverage from `summary` and fail if it is strictly
/// below `floor` percent. On success returns the measured percent so the caller
/// can report both numbers.
fn enforce_coverage_floor(summary: &str, floor: u32) -> Result<f64, String> {
    let measured = parse_total_line_coverage(summary)?;
    if measured < f64::from(floor) {
        Err(format!(
            "line coverage {measured:.2}% is below the committed floor of {floor}%; \
             fix the coverage regression instead of lowering the floor"
        ))
    } else {
        Ok(measured)
    }
}

fn run_dotnet_coverage(root: &Path, coverage_dir: &Path) -> Result<(), String> {
    require_tool_in_path("dotnet")?;
    println!();
    println!("==> C# coverage (coverlet)");
    let dotnet_out = coverage_dir.join("dotnet");
    fs::create_dir_all(&dotnet_out)
        .map_err(|err| format!("create {}: {err}", dotnet_out.display()))?;
    println!();
    println!("==> Building acacia-net cdylib (ffi feature) for C# FFI tests");
    run_status(
        root,
        "cargo",
        &[
            "build".into(),
            "-p".into(),
            "acacia-net".into(),
            "--features".into(),
            "ffi".into(),
        ],
    )?;
    for project in [
        "dotnet/Acacia/Engine/Tests/Acacia.Engine.Tests.csproj",
        "dotnet/Acacia/Editor/Tests/Acacia.Editor.Tests.csproj",
        "dotnet/Acacia/Weaver/Tests/WeaverTests.csproj",
    ] {
        println!();
        println!("==> dotnet test: {project}");
        run_status(
            root,
            "dotnet",
            &[
                "test".into(),
                project.into(),
                "--collect:XPlat Code Coverage".into(),
                "--settings".into(),
                root.join("dotnet/coverlet.runsettings")
                    .display()
                    .to_string(),
                "--results-directory".into(),
                dotnet_out.display().to_string(),
            ],
        )?;
    }
    println!("Cobertura reports under: {}", dotnet_out.display());
    Ok(())
}

fn open_path_best_effort(path: &Path) {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = Command::new(opener).arg(path).status();
}

#[cfg(test)]
#[path = "tests/coverage/mod.rs"]
mod tests;
