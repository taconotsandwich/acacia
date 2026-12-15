//! cargo-mutants' report of a run, and what the gate counts in it.

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

use super::{
    gpu::PackageGpu,
    ledger::{self, Category},
    probe::{self, Missed},
};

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
    /// The missed mutants whose functions the run's build never compiles,
    /// taken out of `missed`: no test could notice them.
    #[serde(skip)]
    pub(super) not_compiled: Vec<String>,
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
    Mutant {
        name: String,
        package: String,
        /// From the root of the tree cargo-mutants ran in.
        file: String,
        /// The function the mutant is in.
        function: Option<Function>,
    },
}

#[derive(Debug, Deserialize)]
pub(super) struct Function {
    pub(super) span: Span,
}

#[derive(Debug, Deserialize)]
pub(super) struct Span {
    pub(super) start: Position,
}

/// A line and a column in characters, both from 1.
#[derive(Debug, Deserialize)]
pub(super) struct Position {
    pub(super) line: usize,
    pub(super) column: usize,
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

#[derive(Serialize)]
struct RunReport<'a> {
    caught: u64,
    missed: u64,
    timeout: u64,
    unviable: u64,
    not_compiled: usize,
    uncounted: UncountedCounts,
    score: f64,
    engine_profile: &'a str,
    gpu_tests: bool,
    gpu_status: &'a str,
    gpu_adapter: Option<&'a str>,
    gpu_steps: &'a [String],
    summary: &'a str,
}

#[derive(Serialize)]
struct UncountedCounts {
    total: usize,
    equivalent: usize,
    production: usize,
    gpu: usize,
    audio_device: usize,
}

fn uncounted_count(outcomes: &MutationOutcomes, category: Category) -> usize {
    outcomes
        .uncounted
        .iter()
        .filter(|(_, uncounted)| *uncounted == category)
        .count()
}

/// The outcomes line: the counts, the score, the engine profile the run's
/// steps were scoped to, and whether GPU tests ran for this package (and on
/// which adapter).
pub(super) fn summary_line(
    outcomes: &MutationOutcomes,
    missed_path: &Path,
    profile: &str,
    gpu: &PackageGpu,
) -> Result<String, String> {
    let score = score(outcomes)?;
    let categories: Vec<_> = Category::ALL
        .iter()
        .map(|category| format!("{} {category}", uncounted_count(outcomes, *category)))
        .collect();
    Ok(format!(
        "==> Mutation outcomes: {} caught, {} missed, {} timeout, {} unviable, {} not compiled, {} uncounted \
         ({}), score {score:.2}%; engine profile {profile}; {}; {}",
        outcomes.caught,
        outcomes.missed,
        outcomes.timeout,
        outcomes.unviable,
        outcomes.not_compiled.len(),
        outcomes.uncounted.len(),
        categories.join(", "),
        gpu.describe(),
        missed_path.display()
    ))
}

fn write_report(
    outcomes: &MutationOutcomes,
    missed_path: &Path,
    profile: &str,
    gpu: &PackageGpu,
    summary: &str,
) -> Result<(), String> {
    let report = RunReport {
        caught: outcomes.caught,
        missed: outcomes.missed,
        timeout: outcomes.timeout,
        unviable: outcomes.unviable,
        not_compiled: outcomes.not_compiled.len(),
        uncounted: UncountedCounts {
            total: outcomes.uncounted.len(),
            equivalent: uncounted_count(outcomes, Category::Equivalent),
            production: uncounted_count(outcomes, Category::Production),
            gpu: uncounted_count(outcomes, Category::Gpu),
            audio_device: uncounted_count(outcomes, Category::AudioDevice),
        },
        score: score(outcomes)?,
        engine_profile: profile,
        gpu_tests: gpu.gpu_tests_ran(),
        gpu_status: gpu.status_label(),
        gpu_adapter: gpu.adapter(),
        gpu_steps: gpu.steps(),
        summary,
    };
    let report_path = missed_path.with_file_name("report.json");
    let body = serde_json::to_string_pretty(&report)
        .map_err(|error| format!("serialize {}: {error}", report_path.display()))?;
    fs::write(&report_path, format!("{body}\n")).map_err(|error| format!("write {}: {error}", report_path.display()))
}

/// Leaves the ledgered mutants, and the missed ones `build` never compiles,
/// out of the run's report and prints its outcomes. The run passes only
/// when its tests caught every counted mutant and none of the active
/// ledgered ones.
pub(super) fn judge(
    mut outcomes: MutationOutcomes,
    missed_path: &Path,
    uncounted: &[&ledger::Entry],
    build: &probe::Build<'_>,
    profile: &str,
    gpu: &PackageGpu,
) -> Result<(), String> {
    let told_apart = ledger::score_out(&mut outcomes, uncounted, gpu.gpu_tests_ran())?;
    let missed = counted_misses(&outcomes);
    if !missed.is_empty() {
        let not_compiled = probe::not_compiled(build, &missed)?;
        for name in &not_compiled {
            println!("==> Not compiled by the run's build, not counted: {name}");
        }
        outcomes.missed = outcomes
            .missed
            .checked_sub(not_compiled.len() as u64)
            .ok_or("the mutation report lists more missed mutants than it counts")?;
        outcomes.not_compiled = not_compiled;
    }
    for entry in uncounted {
        if outcomes.uncounted.iter().any(|(name, _)| *name == entry.mutant) {
            println!("==> Uncounted, {} ({}): {}", entry.category, entry.reason, entry.mutant);
        }
    }
    let summary = summary_line(&outcomes, missed_path, profile, gpu)?;
    write_report(&outcomes, missed_path, profile, gpu, &summary)?;
    println!("{summary}");
    if !told_apart.is_empty() {
        return Err(format!(
            "tests caught mutants {} leaves uncounted; each entry is wrong or stale:\n{}",
            ledger::LEDGER,
            told_apart.join("\n")
        ));
    }
    // A timed-out mutant counts as caught; only a missed one fails the run.
    if outcomes.missed > 0 {
        return Err(format!(
            "no test noticed {} of the mutants:\n  {}",
            outcomes.missed,
            survivors(&outcomes).join("\n  ")
        ));
    }
    Ok(())
}

/// Whether the run found mutants and every one failed to build, so it
/// tested none.
pub(super) fn all_unviable(outcomes: &MutationOutcomes) -> bool {
    outcomes.unviable > 0 && outcomes.caught == 0 && outcomes.missed == 0 && outcomes.timeout == 0
}

/// The missed mutants that count, by name: all but the ledgered ones and
/// those the run's build never compiles.
pub(super) fn survivors(outcomes: &MutationOutcomes) -> Vec<&str> {
    missed_mutants(outcomes).into_iter().map(|(name, _, _)| name).collect()
}

/// The missed mutants that count, each with where its function starts, for
/// the probe build.
pub(super) fn counted_misses(outcomes: &MutationOutcomes) -> Vec<Missed> {
    missed_mutants(outcomes)
        .into_iter()
        .map(|(name, file, function)| Missed {
            name: name.to_string(),
            file: file.to_string(),
            function: function.map(|function| (function.span.start.line, function.span.start.column)),
        })
        .collect()
}

fn missed_mutants(outcomes: &MutationOutcomes) -> Vec<(&str, &str, Option<&Function>)> {
    outcomes
        .outcomes
        .iter()
        .filter(|outcome| outcome.summary == "MissedMutant")
        .filter_map(|outcome| match &outcome.scenario {
            Scenario::Mutant {
                name, file, function, ..
            } if !outcomes.uncounted.iter().any(|(uncounted, _)| uncounted == name)
                && !outcomes.not_compiled.contains(name) =>
            {
                Some((name.as_str(), file.as_str(), function.as_ref()))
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
    if tested == 0 && outcomes.uncounted.is_empty() && outcomes.not_compiled.is_empty() {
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
