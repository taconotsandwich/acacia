use std::{
    collections::BTreeMap,
    ffi::OsStr,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use acacia_dev_support::dev_tools::{INSTALL_HINT, PINS};
use acacia_dev_support::{
    cargo_subcommand_command, process_helpers::exit_status_label, require_tool_in_path, workspace_root,
};

mod gate;
mod host_files;
mod ledger;

// Committed whole-percent floor for the pinned mutation-testing scope. This is a
// ratchet: raise it as the score rises, and never lower it. A run below the floor
// means a mutation-score regression to fix, not a number to relax.
const MUTATION_SCORE_FLOOR_PCT: u32 = 76;

pub(crate) fn mutants(args: Vec<String>) -> Result<(), String> {
    let args = acacia_dev_support::prepare_clap_args(
        &args,
        &["--base", "--host-tiers", "--cross-tiers", "--test-package", "--shard"],
    );
    let options: MutationOptions = acacia_dev_support::parse_clap("mutants", &args)?;
    if options.help {
        println!("Usage: just prove mutants [diff|package|render|sweep] [OPTIONS]");
        println!();
        println!("Default: mutation-test changes against main, including uncommitted edits.");
        println!("  diff    Test changes since the merge base; --base defaults to main.");
        println!("  package Test one package; accepts --test-package <name> and --shard k/N.");
        println!("  render  Test render configuration and enforce its mutation-score floor.");
        println!("  sweep   Run the full workspace sweep; manual/overnight only.");
        println!("  -h, --help  Show this help.");
        return Ok(());
    }
    if options.host_tiers.is_empty() || options.cross_tiers.is_empty() {
        return Err("--host-tiers and --cross-tiers are required by just prove mutants".to_string());
    }
    if options.base.is_some() && !matches!(options.scope, MutationScope::Diff) {
        return Err("--base is only valid for mutants diff".to_string());
    }
    if !options.test_package.is_empty() && !matches!(options.scope, MutationScope::Package) {
        return Err("--test-package is only valid for mutants package".to_string());
    }
    if options.shard.is_some() && !matches!(options.scope, MutationScope::Package) {
        return Err("--shard is only valid for mutants package".to_string());
    }
    if options.package.is_some() && !matches!(options.scope, MutationScope::Package) {
        return Err("a package name is only valid for mutants package".to_string());
    }
    let root = workspace_root()?;
    let ledger = ledger::load(&root)?;
    match options.scope {
        MutationScope::Diff => run_diff(&root, options.base.as_deref().unwrap_or("main"), &options, &ledger),
        MutationScope::Package => run_package(&root, &options, &ledger),
        MutationScope::Render => run_render(&root, &options),
        MutationScope::Sweep => run_sweep(&root, &options, &ledger),
    }
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum MutationScope {
    Diff,
    Package,
    Render,
    Sweep,
}

#[derive(clap::Parser)]
#[command(disable_help_flag = true, disable_version_flag = true, color = clap::ColorChoice::Never)]
struct MutationOptions {
    #[arg(value_enum, default_value = "diff")]
    scope: MutationScope,
    #[arg(long)]
    base: Option<String>,
    #[arg(long, hide = true, default_value = "")]
    host_tiers: String,
    #[arg(long, hide = true, default_value = "")]
    cross_tiers: String,
    package: Option<String>,
    #[arg(long)]
    test_package: Vec<String>,
    #[arg(long)]
    shard: Option<String>,
    #[arg(long)]
    help: bool,
}

fn require_mutants() -> Result<(), String> {
    require_tool_in_path("cargo-mutants")
        .map_err(|_| format!("cargo-mutants {} is not installed; {INSTALL_HINT}", PINS.cargo_mutants))
}

fn run_diff(root: &Path, base: &str, options: &MutationOptions, ledger: &[ledger::Entry]) -> Result<(), String> {
    let merge_base = Command::new("git")
        .current_dir(root)
        .args(["merge-base", "--", "HEAD", base])
        .output()
        .map_err(|err| format!("run git merge-base: {err}"))?;
    if !merge_base.status.success() {
        return Err(format!(
            "git merge-base failed: {}",
            String::from_utf8_lossy(&merge_base.stderr).trim()
        ));
    }
    let revision = String::from_utf8(merge_base.stdout).map_err(|err| format!("read merge base: {err}"))?;
    let diff = tempfile::NamedTempFile::new().map_err(|err| format!("create mutation diff: {err}"))?;
    let output = diff.reopen().map_err(|err| format!("open mutation diff: {err}"))?;
    let status = Command::new("git")
        .current_dir(root)
        .args(["diff", revision.trim(), "--"])
        .stdout(output)
        .status()
        .map_err(|err| format!("run git diff: {err}"))?;
    if !status.success() {
        return Err(format!("git diff failed with {}", exit_status_label(status)));
    }
    if diff
        .as_file()
        .metadata()
        .map_err(|err| format!("read mutation diff: {err}"))?
        .len()
        == 0
    {
        println!("No changes to test.");
        return Ok(());
    }
    let changed = Command::new("git")
        .current_dir(root)
        .args(["diff", revision.trim(), "--name-only", "-z", "--", "*.rs"])
        .output()
        .map_err(|err| format!("list changed mutation sources: {err}"))?;
    if !changed.status.success() {
        return Err(format!("list changed mutation sources failed with {}", changed.status));
    }
    let changed = String::from_utf8(changed.stdout).map_err(|err| format!("read changed source paths: {err}"))?;
    let changed: Vec<PathBuf> = changed
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .collect();
    if changed.is_empty() {
        println!("No Rust source changes to test.");
        return Ok(());
    }
    let packages = scoped_packages(root, Some(&changed), options)?;
    if packages.is_empty() {
        println!("No host-runnable Rust source changes to test.");
        return Ok(());
    }
    let equivalent = equivalent_mutants(root, ledger, &packages)?;
    let output = root.join("target/mutants");
    run_scope(
        root,
        ScopeRun {
            scope: &["--in-diff".as_ref(), diff.path().as_os_str()],
            package_names: &packages,
            output: &output,
            test_packages: &[],
            shard: None,
            baseline: None,
            environment: &BTreeMap::new(),
            equivalent: &equivalent,
            may_find_none: true,
        },
    )
}

fn run_sweep(root: &Path, options: &MutationOptions, ledger: &[ledger::Entry]) -> Result<(), String> {
    let packages = scoped_packages(root, None, options)?;
    if packages.is_empty() {
        println!("No host-runnable packages to test.");
        return Ok(());
    }
    let equivalent = equivalent_mutants(root, ledger, &packages)?;
    let output = root.join("target/mutants");
    run_scope(
        root,
        ScopeRun {
            scope: &[],
            package_names: &packages,
            output: &output,
            test_packages: &[],
            shard: None,
            baseline: None,
            environment: &BTreeMap::new(),
            equivalent: &equivalent,
            may_find_none: false,
        },
    )
}

fn run_package(root: &Path, options: &MutationOptions, ledger: &[ledger::Entry]) -> Result<(), String> {
    let package = options.package.as_deref().ok_or_else(package_usage)?;
    let output = gate::package_output(root, package, options.shard.as_deref())?;
    let gate = gate::Gate::load(root, &options.host_tiers, &options.cross_tiers)?;
    gate.require_package(package)?;
    for test_package in &options.test_package {
        gate.require_package(test_package)?;
    }
    let packages = [package.to_string()];
    let equivalent = equivalent_mutants(root, ledger, &packages)?;
    let step_ids = gate.package_steps(package, &options.test_package);
    let environment = gate.selected_environment(root, &step_ids)?;
    let baseline = gate.baseline(root, &step_ids, &output.join("baseline"))?;
    run_scope(
        root,
        ScopeRun {
            scope: &[],
            package_names: &packages,
            output: &output,
            test_packages: &options.test_package,
            shard: options.shard.as_deref(),
            baseline: Some(baseline),
            environment: &environment,
            equivalent: &equivalent,
            may_find_none: false,
        },
    )
}

fn run_render(root: &Path, options: &MutationOptions) -> Result<(), String> {
    let gate = gate::Gate::load(root, &options.host_tiers, &options.cross_tiers)?;
    gate.require_package("acacia-render")?;
    let output = root.join("target/mutants");
    require_mutants()?;
    run_mutants(root, &output)?;
    gate::print_summary(&output)?;
    enforce_mutation_score(&output)
}

fn scoped_packages(root: &Path, changed: Option<&[PathBuf]>, options: &MutationOptions) -> Result<Vec<String>, String> {
    let metadata = host_files::metadata_at(root)?;
    let packages = host_files::package_names(&metadata, changed);
    let gate = gate::Gate::load(root, &options.host_tiers, &options.cross_tiers)?;
    Ok(gate.admit(&packages))
}

/// The ledger's entries for `packages`, checked against the mutants they have
/// before any long step runs.
fn equivalent_mutants<'a>(
    root: &Path,
    ledger: &'a [ledger::Entry],
    packages: &[String],
) -> Result<Vec<&'a ledger::Entry>, String> {
    let members = host_files::package_names(&host_files::metadata_at(root)?, None);
    ledger::applicable(ledger, &members, packages, |packages| ledger::list(root, packages))
}

struct ScopeRun<'a> {
    scope: &'a [&'a OsStr],
    package_names: &'a [String],
    output: &'a Path,
    test_packages: &'a [String],
    shard: Option<&'a str>,
    baseline: Option<Duration>,
    environment: &'a BTreeMap<String, String>,
    equivalent: &'a [&'a ledger::Entry],
    /// A diff may change only lines that hold no mutant, and then passes. A
    /// package or sweep that finds none tests nothing, and fails.
    may_find_none: bool,
}

fn run_scope(root: &Path, run: ScopeRun<'_>) -> Result<(), String> {
    require_mutants()?;
    let mut command = cargo_subcommand_command("mutants");
    let snapshot = configure_mutants(&mut command, root, run.output)?;
    command.envs(run.environment);
    let metadata = host_files::metadata(&command)?;
    let packages = host_files::named_packages(&metadata, run.package_names)?;
    let excluded = host_files::exclude(&command, &packages)?;
    command.args(run.scope);
    for package in run.package_names {
        command.arg("--package").arg(package);
    }
    for package in run.test_packages {
        command.arg("--test-package").arg(package);
    }
    if let Some(shard) = run.shard {
        // Shard k of N takes every Nth mutant, so any one shard samples the
        // whole package instead of one run of its files.
        command.arg("--shard").arg(shard).args(["--sharding", "round-robin"]);
    }
    if let Some(baseline) = run.baseline {
        command.arg("--baseline").arg("skip");
        command.arg("--timeout").arg(gate::timeout(baseline).to_string());
    }
    for path in excluded {
        println!("==> Not compiled on this host, left out: {path}");
        command.arg("--exclude").arg(path);
    }
    for entry in run.equivalent {
        println!(
            "==> No test can catch it ({}), left out: {}",
            entry.reason, entry.mutant
        );
        command.arg("--exclude-re").arg(ledger::anchored(&entry.mutant));
    }
    let status = command
        .status()
        .map_err(|err| format!("failed to start cargo: {err}"))?;
    let completed = status.success() || status.code() == Some(2);
    snapshot.finish(completed)?;
    if completed {
        // cargo-mutants writes no report when it finds nothing to test.
        if status.success() && !run.output.join("mutants.out/outcomes.json").is_file() {
            if run.may_find_none {
                println!("==> No mutants in the changed lines.");
                return Ok(());
            }
            return Err(format!(
                "cargo mutants found no mutants to test in {}; an empty scope means the gate is inert",
                run.package_names.join(", ")
            ));
        }
        gate::print_summary(run.output)?;
    }
    if status.success() {
        Ok(())
    } else {
        Err(format!("cargo mutants failed with {}", exit_status_label(status)))
    }
}

fn run_mutants(root: &Path, output: &Path) -> Result<(), String> {
    let mut command = cargo_subcommand_command("mutants");
    let snapshot = configure_mutants(&mut command, root, output)?;
    let status = command
        .args([
            "--package",
            "acacia-render",
            "--file",
            "crates/acacia-render/src/config/merge.rs",
            "--file",
            "crates/acacia-render/src/config/registry.rs",
            "--no-shuffle",
        ])
        .status()
        .map_err(|err| format!("failed to start cargo: {err}"))?;
    snapshot.finish(status.success() || status.code() == Some(2))?;
    if status.success() || status.code() == Some(2) {
        Ok(())
    } else {
        Err(format!(
            "cargo-mutants mutation-score gate: cargo mutants failed with {}",
            exit_status_label(status)
        ))
    }
}

fn configure_mutants(
    command: &mut Command,
    root: &Path,
    output: &Path,
) -> Result<crate::cargo_hack::SourceSnapshot, String> {
    let snapshot = crate::cargo_hack::SourceSnapshot::prepare(root, 1, Command::output)?.discard_on_drop();
    snapshot.configure(command);
    let target = command
        .get_current_dir()
        .expect("snapshot working directory")
        .join("target");
    command
        .env("CARGO_TARGET_DIR", &target)
        .env("CARGO_BUILD_BUILD_DIR", target.join("build"));
    command
        .args(["--in-place", "--config", "mutants.toml", "--output"])
        .arg(output);
    retire_report(output)?;
    Ok(snapshot)
}

fn enforce_mutation_score(output: &Path) -> Result<(), String> {
    let (outcomes, missed_path) = gate::read_outcomes(output)?;
    let score_pct = gate::score(&outcomes)?;
    let denominator = u128::from(outcomes.caught) + u128::from(outcomes.missed) + u128::from(outcomes.timeout);
    let below_floor = u128::from(outcomes.caught) * 100 < u128::from(MUTATION_SCORE_FLOOR_PCT) * denominator;
    if below_floor {
        let missed =
            std::fs::read_to_string(&missed_path).map_err(|err| format!("read {}: {err}", missed_path.display()))?;
        return Err(format!(
            "mutation score {score_pct:.2}% is below the committed floor of \
             {MUTATION_SCORE_FLOOR_PCT}%; fix the mutation-testing regression instead of lowering \
             the floor\n\nSurviving mutants:\n{}",
            missed.trim()
        ));
    }
    println!(
        "==> Mutation score floor OK: {} caught, {} missed, {} unviable, {} total; \
         score {score_pct:.2}% >= floor {MUTATION_SCORE_FLOOR_PCT}%",
        outcomes.caught, outcomes.missed, outcomes.unviable, outcomes.total_mutants
    );
    Ok(())
}

/// Move the last run's report aside, as cargo-mutants does when it writes a
/// new one: a run that finds nothing to test writes none, and must not be
/// read as the last run's.
fn retire_report(output: &Path) -> Result<(), String> {
    let report = output.join("mutants.out");
    if !report.exists() {
        return Ok(());
    }
    let old = output.join("mutants.out.old");
    if old.exists() {
        std::fs::remove_dir_all(&old).map_err(|err| format!("remove {}: {err}", old.display()))?;
    }
    std::fs::rename(&report, &old).map_err(|err| format!("move {} aside: {err}", report.display()))
}

fn package_usage() -> String {
    "Usage: just prove mutants package <name> [--test-package <name>]... [--shard k/N]".to_string()
}

#[cfg(test)]
#[path = "tests/mutants/mod.rs"]
mod tests;
