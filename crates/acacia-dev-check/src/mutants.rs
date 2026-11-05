use std::{fs, path::Path, process::Command};

use acacia_engine_identity::capture;
use serde::Deserialize;

use acacia_dev_support::dev_tools::{INSTALL_HINT, PINS};
use acacia_dev_support::{
    cargo_subcommand_command, process_helpers::exit_status_label, require_tool_in_path,
    workspace_root,
};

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
        println!("Usage: just mutants [diff|render|sweep] [--base <ref>]");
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
        MutationScope::Sweep => run_scope(&root, &[]),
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
    require_tool_in_path("cargo-mutants").map_err(|_| {
        format!(
            "cargo-mutants {} is not installed; {INSTALL_HINT}",
            PINS.cargo_mutants
        )
    })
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
    let revision =
        String::from_utf8(merge_base.stdout).map_err(|err| format!("read merge base: {err}"))?;
    let diff =
        tempfile::NamedTempFile::new().map_err(|err| format!("create mutation diff: {err}"))?;
    let output = diff
        .reopen()
        .map_err(|err| format!("open mutation diff: {err}"))?;
    let status = Command::new("git")
        .current_dir(root)
        .args(["diff", revision.trim(), "--"])
        .stdout(output)
        .status()
        .map_err(|err| format!("run git diff: {err}"))?;
    if !status.success() {
        return Err(format!(
            "git diff failed with {}",
            exit_status_label(status)
        ));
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
    run_scope(root, &["--in-diff".as_ref(), diff.path().as_os_str()])
}

fn run_scope(root: &Path, scope: &[&std::ffi::OsStr]) -> Result<(), String> {
    require_mutants()?;
    let mut command = cargo_subcommand_command("mutants");
    hand_engine_identity(&mut command, root)?;
    let status = command
        .current_dir(root)
        .args(scope)
        .args(["--output", "target/mutants", "--config", "mutants.toml"])
        .status()
        .map_err(|err| format!("failed to start cargo: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "cargo mutants failed with {}",
            exit_status_label(status)
        ))
    }
}

fn run_mutants(root: &Path) -> Result<(), String> {
    let mut command = cargo_subcommand_command("mutants");
    hand_engine_identity(&mut command, root)?;
    let status = command
        .current_dir(root)
        .args([
            "--package",
            "acacia-render",
            "--file",
            "crates/acacia-render/src/config/merge.rs",
            "--file",
            "crates/acacia-render/src/config/registry.rs",
            "--output",
            "target/mutants",
            "--no-shuffle",
            "--config",
            "mutants.toml",
        ])
        .status()
        .map_err(|err| format!("failed to start cargo: {err}"))?;
    if status.success() || status.code() == Some(2) {
        Ok(())
    } else {
        Err(format!(
            "cargo-mutants mutation-score gate: cargo mutants failed with {}",
            exit_status_label(status)
        ))
    }
}

// cargo-mutants builds a copy of the workspace without .git, where the
// engine identity's build script cannot read Git, so it gets this checkout's
// identity. Workspaces without the identity package need none.
fn hand_engine_identity(command: &mut Command, root: &Path) -> Result<(), String> {
    if root
        .join("crates/acacia-engine-identity/Cargo.toml")
        .is_file()
    {
        let identity = capture::from_source(root)?;
        capture::configure(command, &identity)?;
    }
    Ok(())
}

fn enforce_mutation_score(root: &Path) -> Result<(), String> {
    let report_dir = root.join("target/mutants/mutants.out");
    let outcomes_path = report_dir.join("outcomes.json");
    let outcomes_text = fs::read_to_string(&outcomes_path)
        .map_err(|err| format!("read {}: {err}", outcomes_path.display()))?;
    let outcomes: MutationOutcomes = serde_json::from_str(&outcomes_text)
        .map_err(|err| format!("parse {}: {err}", outcomes_path.display()))?;

    if outcomes.total_mutants == 0 {
        return Err(
            "mutation report says zero mutants were tested; an empty scope means the gate is inert"
                .to_string(),
        );
    }

    let denominator =
        u128::from(outcomes.caught) + u128::from(outcomes.missed) + u128::from(outcomes.timeout);
    if denominator == 0 {
        return Err(
            "mutation report has no caught, missed, or timed-out mutants; an empty score denominator means the gate is inert"
                .to_string(),
        );
    }

    let score_pct = outcomes.caught as f64 * 100.0 / denominator as f64;
    let below_floor =
        u128::from(outcomes.caught) * 100 < u128::from(MUTATION_SCORE_FLOOR_PCT) * denominator;
    if below_floor {
        let missed_path = report_dir.join("missed.txt");
        let missed = fs::read_to_string(&missed_path)
            .map_err(|err| format!("read {}: {err}", missed_path.display()))?;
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
