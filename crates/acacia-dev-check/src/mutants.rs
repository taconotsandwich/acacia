use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use serde::Deserialize;

use acacia_dev_support::dev_tools::{INSTALL_HINT, PINS};
use acacia_dev_support::{
    cargo_subcommand_command, process_helpers::exit_status_label, require_tool_in_path, workspace_root,
};

mod host_files;

// Committed whole-percent floor for the pinned mutation-testing scope. This is a
// ratchet: raise it as the score rises, and never lower it. A run below the floor
// means a mutation-score regression to fix, not a number to relax.
const MUTATION_SCORE_FLOOR_PCT: u32 = 76;

#[derive(Deserialize)]
struct MutationOutcomes {
    total_mutants: u64,
    missed: u64,
    caught: u64,
    timeout: u64,
    unviable: u64,
}

pub(crate) fn mutants(args: Vec<String>) -> Result<(), String> {
    let args = acacia_dev_support::prepare_clap_args(&args, &["--base"]);
    let options: MutationOptions = acacia_dev_support::parse_clap("mutants", &args)?;
    if options.help {
        println!("Usage: just prove mutants [diff|render|sweep] [--base <ref>]");
        println!();
        println!("Default: mutation-test changes against main, including uncommitted edits.");
        println!("  diff    Test changes since the merge base; --base defaults to main.");
        println!("  render  Test render configuration and enforce its mutation-score floor.");
        println!("  sweep   Run the full workspace sweep; manual/overnight only.");
        println!("  -h, --help  Show this help.");
        return Ok(());
    }
    if options.base.is_some() && !matches!(options.scope, MutationScope::Diff) {
        return Err("--base is only valid for mutants diff".to_string());
    }
    let root = workspace_root()?;
    match options.scope {
        MutationScope::Diff => run_diff(&root, options.base.as_deref().unwrap_or("main")),
        MutationScope::Render => {
            require_mutants()?;
            run_mutants(&root)?;
            enforce_mutation_score(&root)
        }
        MutationScope::Sweep => run_scope(&root, &[], None),
    }
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum MutationScope {
    Diff,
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
    #[arg(long)]
    help: bool,
}

fn require_mutants() -> Result<(), String> {
    require_tool_in_path("cargo-mutants")
        .map_err(|_| format!("cargo-mutants {} is not installed; {INSTALL_HINT}", PINS.cargo_mutants))
}

fn run_diff(root: &Path, base: &str) -> Result<(), String> {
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
    run_scope(root, &["--in-diff".as_ref(), diff.path().as_os_str()], Some(&changed))
}

fn run_scope(root: &Path, scope: &[&std::ffi::OsStr], changed: Option<&[PathBuf]>) -> Result<(), String> {
    require_mutants()?;
    let mut command = cargo_subcommand_command("mutants");
    let snapshot = configure_mutants(&mut command, root)?;
    let metadata = host_files::metadata(&command)?;
    let packages = host_files::packages(&metadata, changed);
    if packages.is_empty() {
        println!("No Rust source changes to test.");
        return snapshot.finish(true);
    }
    let excluded = host_files::exclude(&command, &packages)?;
    command.args(scope);
    for package in packages {
        command.args(["--package", package.name.as_str()]);
    }
    for path in excluded {
        println!("==> Not compiled on this host, left out: {path}");
        command.args(["--exclude", &path]);
    }
    let status = command
        .status()
        .map_err(|err| format!("failed to start cargo: {err}"))?;
    snapshot.finish(status.success() || status.code() == Some(2))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("cargo mutants failed with {}", exit_status_label(status)))
    }
}

fn run_mutants(root: &Path) -> Result<(), String> {
    let mut command = cargo_subcommand_command("mutants");
    let snapshot = configure_mutants(&mut command, root)?;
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

// Use the same isolated, prepared source tree as feature checks. A gitignore
// copy drops vendored dependencies; an unfiltered copy takes build outputs.
fn configure_mutants(command: &mut Command, root: &Path) -> Result<crate::cargo_hack::SourceSnapshot, String> {
    let snapshot = crate::cargo_hack::SourceSnapshot::prepare(root, 1, Command::output)?.discard_on_drop();
    snapshot.configure(command);
    // Mutants leave binaries built from modified source behind. They must not
    // enter the feature cache, whose next snapshot restores original mtimes.
    let target = command
        .get_current_dir()
        .expect("snapshot working directory")
        .join("target");
    command
        .env("CARGO_TARGET_DIR", &target)
        .env("CARGO_BUILD_BUILD_DIR", target.join("build"));
    command
        .args(["--in-place", "--config", "mutants.toml", "--output"])
        .arg(root.join("target/mutants"));
    Ok(snapshot)
}

fn enforce_mutation_score(root: &Path) -> Result<(), String> {
    let report_dir = root.join("target/mutants/mutants.out");
    let outcomes_path = report_dir.join("outcomes.json");
    let outcomes_text =
        fs::read_to_string(&outcomes_path).map_err(|err| format!("read {}: {err}", outcomes_path.display()))?;
    let outcomes: MutationOutcomes =
        serde_json::from_str(&outcomes_text).map_err(|err| format!("parse {}: {err}", outcomes_path.display()))?;

    if outcomes.total_mutants == 0 {
        return Err(
            "mutation report says zero mutants were tested; an empty scope means the gate is inert".to_string(),
        );
    }

    let denominator = u128::from(outcomes.caught) + u128::from(outcomes.missed) + u128::from(outcomes.timeout);
    if denominator == 0 {
        return Err(
            "mutation report has no caught, missed, or timed-out mutants; an empty score denominator means the gate is inert"
                .to_string(),
        );
    }

    let score_pct = outcomes.caught as f64 * 100.0 / denominator as f64;
    let below_floor = u128::from(outcomes.caught) * 100 < u128::from(MUTATION_SCORE_FLOOR_PCT) * denominator;
    if below_floor {
        let missed_path = report_dir.join("missed.txt");
        let missed =
            fs::read_to_string(&missed_path).map_err(|err| format!("read {}: {err}", missed_path.display()))?;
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

#[cfg(test)]
#[path = "tests/mutants/mod.rs"]
mod tests;
