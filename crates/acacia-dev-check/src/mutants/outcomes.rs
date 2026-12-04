//! cargo-mutants' report of a run, and what the gate counts in it.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::Deserialize;

use super::ledger::Category;

/// cargo-mutants' `outcomes.json`, with the ledgered mutants scored out.
#[derive(Debug, Default, Deserialize)]
pub(super) struct MutationOutcomes {
    pub(super) total_mutants: u64,
    pub(super) missed: u64,
    pub(super) caught: u64,
    pub(super) timeout: u64,
    pub(super) unviable: u64,
    /// What each scenario the run tested came to.
    pub(super) outcomes: Vec<Outcome>,
    /// The ledgered mutants the run missed, with their category, taken out
    /// of `missed`: they count neither way.
    #[serde(skip)]
    pub(super) uncounted: Vec<(String, Category)>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Outcome {
    pub(super) scenario: Scenario,
    /// `CaughtMutant`, `MissedMutant`, `Timeout` or `Unviable` for a mutant.
    pub(super) summary: String,
}

#[derive(Debug, Deserialize)]
pub(super) enum Scenario {
    Baseline,
    Mutant { name: String, package: String },
}

pub(super) fn read_outcomes(output: &Path) -> Result<(MutationOutcomes, PathBuf), String> {
    let report = output.join("mutants.out");
    let outcomes_path = report.join("outcomes.json");
    let outcomes =
        fs::read_to_string(&outcomes_path).map_err(|error| format!("read {}: {error}", outcomes_path.display()))?;
    let outcomes =
        serde_json::from_str(&outcomes).map_err(|error| format!("parse {}: {error}", outcomes_path.display()))?;
    Ok((outcomes, report.join("missed.txt")))
}

pub(super) fn summary_line(outcomes: &MutationOutcomes, missed_path: &Path) -> Result<String, String> {
    let score = score(outcomes)?;
    let categories: Vec<_> = Category::ALL
        .iter()
        .map(|category| {
            let count = outcomes
                .uncounted
                .iter()
                .filter(|(_, uncounted)| uncounted == category)
                .count();
            format!("{count} {category}")
        })
        .collect();
    Ok(format!(
        "==> Mutation outcomes: {} caught, {} missed, {} timeout, {} unviable, {} uncounted ({}), score \
         {score:.2}%; {}",
        outcomes.caught,
        outcomes.missed,
        outcomes.timeout,
        outcomes.unviable,
        outcomes.uncounted.len(),
        categories.join(", "),
        missed_path.display()
    ))
}

/// The missed mutants that count, by name: all but the ledgered ones.
pub(super) fn survivors(outcomes: &MutationOutcomes) -> Vec<&str> {
    outcomes
        .outcomes
        .iter()
        .filter(|outcome| outcome.summary == "MissedMutant")
        .filter_map(|outcome| match &outcome.scenario {
            Scenario::Mutant { name, .. } if !outcomes.uncounted.iter().any(|(uncounted, _)| uncounted == name) => {
                Some(name.as_str())
            }
            _ => None,
        })
        .collect()
}

/// The percent of counted mutants caught. A timed-out mutant counts as
/// caught: a mutant that makes code loop forever can only time out, and a
/// hung test fails its suite. With every tested mutant ledgered, none
/// survived.
pub(super) fn score(outcomes: &MutationOutcomes) -> Result<f64, String> {
    let (detected, tested) = score_parts(outcomes)?;
    if tested == 0 {
        return Ok(100.0);
    }
    Ok(detected as f64 * 100.0 / tested as f64)
}

/// The caught and timed-out mutants, and those plus the missed ones.
pub(super) fn score_parts(outcomes: &MutationOutcomes) -> Result<(u128, u128), String> {
    if outcomes.total_mutants == 0 {
        return Err(
            "mutation report says zero mutants were tested; an empty scope means the gate is inert".to_string(),
        );
    }
    let detected = u128::from(outcomes.caught) + u128::from(outcomes.timeout);
    let tested = detected + u128::from(outcomes.missed);
    if tested == 0 && outcomes.uncounted.is_empty() {
        return Err(
            "mutation report has no caught, missed, or timed-out mutants; an empty score \
             denominator means the gate is inert"
                .to_string(),
        );
    }
    Ok((detected, tested))
}

#[cfg(test)]
#[path = "../tests/mutants/outcomes.rs"]
mod tests;
