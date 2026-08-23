use std::{fs, path::Path};

use serde::Deserialize;

use crate::{cargo_subcommand_command, exit_status_label, require_tool_in_path, workspace_root};

// Committed whole-percent floor for the pinned mutation-testing scope. This is a
// ratchet: raise it as the score rises, and never lower it. A run below the floor
// means a mutation-score regression to fix, not a number to relax.
const MUTATION_SCORE_FLOOR_PCT: u32 = 76;
const INSTALL_HINT: &str = "cargo install --locked cargo-mutants@27.1.0";

#[derive(Deserialize)]
struct MutationOutcomes {
    total_mutants: u64,
    missed: u64,
    caught: u64,
    timeout: u64,
    unviable: u64,
}

pub(crate) fn mutants(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: cargo run -p acacia-dev -- mutants".to_string());
    }

    require_tool_in_path("cargo-mutants")
        .map_err(|_| format!("cargo-mutants is not installed; run `{INSTALL_HINT}`"))?;
    let root = workspace_root()?;
    run_mutants(&root)?;
    enforce_mutation_score(&root)
}

fn run_mutants(root: &Path) -> Result<(), String> {
    let status = cargo_subcommand_command("mutants")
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
