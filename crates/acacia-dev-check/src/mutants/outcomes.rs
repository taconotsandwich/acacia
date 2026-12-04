//! cargo-mutants' report of a run, and what the gate counts in it.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::Deserialize;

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
    /// The ledgered mutants the run missed, taken out of `missed`: no test
    /// can tell them apart, so they count neither way.
    #[serde(skip)]
    pub(super) equivalent: Vec<String>,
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
    Ok(format!(
        "==> Mutation outcomes: {} caught, {} missed, {} timeout, {} unviable, {} equivalent, score {score:.2}%; {}",
        outcomes.caught,
        outcomes.missed,
        outcomes.timeout,
        outcomes.unviable,
        outcomes.equivalent.len(),
        missed_path.display()
    ))
}

pub(super) fn print_summary(output: &Path) -> Result<(), String> {
    let (outcomes, missed_path) = read_outcomes(output)?;
    println!("{}", summary_line(&outcomes, &missed_path)?);
    Ok(())
}

/// The missed mutants that count, by name: all but the ledgered ones.
pub(super) fn survivors(outcomes: &MutationOutcomes) -> Vec<&str> {
    outcomes
        .outcomes
        .iter()
        .filter(|outcome| outcome.summary == "MissedMutant")
        .filter_map(|outcome| match &outcome.scenario {
            Scenario::Mutant { name, .. } if !outcomes.equivalent.contains(name) => Some(name.as_str()),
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
    if tested == 0 && outcomes.equivalent.is_empty() {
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
