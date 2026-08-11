use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::{formal::live_projection, workspace_root};

#[cfg(test)]
use super::cache::StepCacheEntry;
use super::{
    cache::{whole_tree_source_identity, SharedStepCache, SharedStepCacheEntry, StepCacheAccess},
    evidence::validate_cargo_test_catalog,
    identity::verifier_source_identity_error,
    initialization::report_initialization_failure,
    options::{default_log_dir, verify_plan_json, VerifyMode, VerifyOptions, VerifyTier},
    prewarm::{prewarm_commands, run_prewarm},
    process::automatic_process_capacity,
    report::{format_step_report, format_summary, StepOutcome, StepReport, VerifySummary},
    run_lock::VerifyRunLock,
    schedule::step_schedules,
    step::{Step, StepRunConfig},
};

#[path = "runner/cache_identity.rs"]
mod cache_identity;
#[path = "runner/catalog.rs"]
mod catalog;
#[path = "runner/evidence_report.rs"]
mod evidence_report;
#[path = "runner/presentation.rs"]
mod presentation;
#[path = "runner/record.rs"]
mod record;
#[path = "runner/scheduler.rs"]
mod scheduler;
pub(crate) use cache_identity::reusable_step_ids;
use cache_identity::{cache_input_stability_error, source_stability_error, step_fingerprints};
#[cfg(test)]
pub(crate) use cache_identity::{step_cache_salt, step_fingerprint};
use catalog::select_steps;
pub(crate) use evidence_report::evidence;
#[cfg(test)]
pub(crate) use evidence_report::{format_rows, tier_rows, unrecorded_error};
pub(crate) use presentation::{
    format_check_help, format_plan_help, format_plan_if_requested, format_tier_catalog,
};
use record::record_passed_inventories;
use scheduler::{execute_wave, WaveScheduler};

pub(crate) fn check(args: Vec<String>) -> Result<(), String> {
    run(args, VerifyMode::Check)
}

pub(crate) fn plan(args: Vec<String>) -> Result<(), String> {
    run(args, VerifyMode::Plan)
}

pub(crate) fn tiers(args: Vec<String>) -> Result<(), String> {
    if !args.is_empty() {
        return Err("tiers accepts no arguments".to_string());
    }
    let root = workspace_root()?;
    if let Some(reason) = verifier_source_identity_error(&root) {
        return Err(reason);
    }
    for tier in VerifyTier::ALL {
        let catalog_steps = tier.steps();
        select_steps(&catalog_steps, &[], &[])?;
        crate::formal::validate_formal_structure_plan(&catalog_steps)?;
    }
    let all_steps = VerifyTier::AllAvailable.steps();
    validate_cargo_test_catalog(&root, &all_steps)?;
    live_projection()?;
    print!("{}", format_tier_catalog());
    Ok(())
}

fn run(args: Vec<String>, mode: VerifyMode) -> Result<(), String> {
    let stdout = std::io::stdout();
    run_with_output(args, mode, None, &mut stdout.lock())
}

#[cfg(test)]
pub(crate) fn run_with_root_output(
    args: Vec<String>,
    mode: VerifyMode,
    root: &Path,
    output: &mut dyn Write,
) -> Result<(), String> {
    run_with_output(args, mode, Some(root), output)
}

fn run_with_output(
    args: Vec<String>,
    mode: VerifyMode,
    root_override: Option<&Path>,
    output: &mut dyn Write,
) -> Result<(), String> {
    let options = match mode {
        VerifyMode::Check => VerifyOptions::parse(args)?,
        VerifyMode::Plan => VerifyOptions::parse_plan(args)?,
    };
    let root = match root_override {
        Some(root) => root.to_path_buf(),
        None => match workspace_root() {
            Ok(root) => root,
            Err(reason) => {
                let log_dir = options.log_dir.clone().unwrap_or_else(|| {
                    std::path::PathBuf::from("target/acacia-dev/initialization")
                });
                return report_initialization_failure(
                    output,
                    &options,
                    &log_dir,
                    "verify.workspace-root",
                    "verifier workspace root",
                    reason,
                );
            }
        },
    };
    let log_dir = options
        .log_dir
        .clone()
        .unwrap_or_else(|| default_log_dir(&root, options.tier));
    if let Some(reason) = verifier_source_identity_error(&root) {
        return report_initialization_failure(
            output,
            &options,
            &log_dir,
            "verify.implementation-identity",
            "verifier implementation identity",
            reason,
        );
    }
    if options.help {
        let help = match mode {
            VerifyMode::Check => format_check_help(),
            VerifyMode::Plan => format_plan_help(),
        };
        write!(output, "{help}").map_err(|error| format!("write verifier help: {error}"))?;
        return Ok(());
    }

    let catalog_steps = options.tier.steps();
    let steps = match select_steps(&catalog_steps, &options.only, &options.skip) {
        Ok(steps) => steps,
        Err(reason) => {
            return report_initialization_failure(
                output,
                &options,
                &log_dir,
                "verify.catalog-selection",
                "verifier catalog selection",
                reason,
            )
        }
    };
    if let Err(reason) = crate::formal::validate_formal_structure_plan(&steps) {
        return report_initialization_failure(
            output,
            &options,
            &log_dir,
            "verify.formal-structure-plan",
            "formal structure plan",
            reason,
        );
    }
    if options.mode == VerifyMode::Check {
        if let Some(reason) = options.tier.host_requirement_error() {
            return report_initialization_failure(
                output,
                &options,
                &log_dir,
                "verify.tier-host",
                "verification tier host",
                reason,
            );
        }
    }
    let validate_cargo_inventory = |output: &mut dyn Write| {
        if let Err(reason) = validate_cargo_test_catalog(&root, &catalog_steps) {
            return report_initialization_failure(
                output,
                &options,
                &log_dir,
                "verify.cargo-target-inventory",
                "Cargo test target inventory",
                reason,
            );
        }
        Ok(())
    };
    let projection = match live_projection() {
        Ok(projection) => projection,
        Err(reason) => {
            return report_initialization_failure(
                output,
                &options,
                &log_dir,
                "verify.formal-projection",
                "formal catalog projection",
                reason,
            )
        }
    };

    if options.mode == VerifyMode::Plan {
        validate_cargo_inventory(output)?;
        if options.json {
            writeln!(
                output,
                "{}",
                verify_plan_json(options.tier, &steps, &options)
            )
            .map_err(|error| format!("write verifier JSON plan: {error}"))?;
        } else if let Some(plan) = format_plan_if_requested(options.tier, &steps, &options) {
            write!(output, "{plan}").map_err(|error| format!("write verifier plan: {error}"))?;
        }
        return Ok(());
    }
    let _run_lock = match VerifyRunLock::acquire(&root) {
        Ok(lock) => lock,
        Err(reason) => {
            return report_initialization_failure(
                output,
                &options,
                &log_dir,
                "verify.run-lock",
                "exclusive verifier run lock",
                reason,
            )
        }
    };
    let run_source_identity = match whole_tree_source_identity(&root) {
        Ok(identity) => identity,
        Err(reason) => {
            return report_initialization_failure(
                output,
                &options,
                &log_dir,
                "verify.source-stability",
                "whole-tree source stability",
                format!("capture verifier source identity: {reason}"),
            )
        }
    };
    if let Some(reason) = verifier_source_identity_error(&root) {
        return report_initialization_failure(
            output,
            &options,
            &log_dir,
            "verify.implementation-identity",
            "verifier implementation identity",
            reason,
        );
    }
    if let Err(error) = std::fs::create_dir_all(&log_dir) {
        return report_initialization_failure(
            output,
            &options,
            &log_dir,
            "verify.log-directory",
            "verifier log directory",
            format!("create verifier log dir {}: {error}", log_dir.display()),
        );
    }
    validate_cargo_inventory(output)?;

    if options.json {
        writeln!(
            output,
            "{}",
            verify_plan_json(options.tier, &steps, &options)
        )
        .map_err(|error| format!("write verifier JSON plan: {error}"))?;
    }

    let cache = (!options.no_cache).then(|| SharedStepCache::load(&root));
    let prewarm_fingerprints = step_fingerprints(
        &root,
        &steps,
        cache.is_some(),
        options.timeout_override,
        Some(&projection),
    )?;
    // --all keeps the cache open for writing and only stops it answering, so a
    // full run leaves every step warm; --no-cache still neither reads nor writes.
    // --record joins it: a reused step produces no review to record from.
    let reuse_recorded = !options.all && !options.record;

    // Compile the tier's binaries untimed up front so each step's timeout only
    // ever measures execution, never a cold-cache compile.
    if !options.no_prewarm {
        let reusable = match cache.as_ref() {
            Some(cache) => cache.with(|cache| {
                reusable_step_ids(
                    &root,
                    &steps,
                    &prewarm_fingerprints,
                    Some(cache),
                    reuse_recorded,
                )
            }),
            None => reusable_step_ids(&root, &steps, &prewarm_fingerprints, None, reuse_recorded),
        };
        let commands = prewarm_commands(&steps, |step| {
            reusable.contains(step.id.as_str()) || step.unavailable_reason().is_some()
        });
        if !commands.is_empty() {
            run_prewarm(&commands, &root, &log_dir, options.json)?;
        }
    }

    let started = Instant::now();
    let run_fingerprints = step_fingerprints(
        &root,
        &steps,
        cache.is_some(),
        options.timeout_override,
        Some(&projection),
    )?;
    let schedules = step_schedules(&steps);
    let mut scheduler = WaveScheduler::new(&schedules, automatic_process_capacity())?;
    let mut indexed_reports = Vec::new();
    let mut next_report_index = 0;

    while let Some(wave) = scheduler.next_wave()? {
        let outcomes =
            execute_wave(&wave, |index| {
                let step = &steps[index];
                let fingerprint = run_fingerprints[index].as_deref();
                let entry = cache.as_ref().zip(fingerprint).map(|(cache, fingerprint)| {
                    SharedStepCacheEntry {
                        cache,
                        fingerprint,
                        reuse: reuse_recorded,
                    }
                });
                run_or_reuse_step_guarded(
                    step,
                    &root,
                    &StepRunConfig {
                        index,
                        timeout: options.effective_timeout(step),
                        log_dir: Some(&log_dir),
                    },
                    entry,
                    Some(&run_source_identity),
                    Some(&projection),
                )
            });
        scheduler.complete(&wave)?;

        let mut infrastructure_error = None;
        let mut stop = false;
        for (index, outcome) in outcomes {
            match outcome {
                Ok(report) => {
                    stop |= should_stop_after_step(
                        &steps[index],
                        &report,
                        options.tier,
                        options.keep_going,
                    );
                    indexed_reports.push((index, report));
                }
                Err(reason) if infrastructure_error.is_none() => {
                    infrastructure_error = Some(reason);
                }
                Err(_) => {}
            }
        }
        indexed_reports.sort_by_key(|(index, _)| *index);
        if !options.json {
            write_indexed_reports(
                output,
                &indexed_reports,
                steps.len(),
                &mut next_report_index,
                true,
            )?;
        }
        if let Some(reason) = infrastructure_error {
            if !options.json {
                write_indexed_reports(
                    output,
                    &indexed_reports,
                    steps.len(),
                    &mut next_report_index,
                    false,
                )?;
            }
            return Err(reason);
        }
        if stop {
            break;
        }
    }
    if !options.json {
        write_indexed_reports(
            output,
            &indexed_reports,
            steps.len(),
            &mut next_report_index,
            false,
        )?;
    }
    let recordable = options.record.then(|| {
        indexed_reports
            .iter()
            .map(|(index, report)| (*index, report.outcome.clone()))
            .collect::<Vec<_>>()
    });
    let mut reports = indexed_reports
        .into_iter()
        .map(|(_, report)| report)
        .collect::<Vec<_>>();

    let unstable_sources = source_stability_error(&root, &run_source_identity);
    if let Some(reason) = &unstable_sources {
        let already_reported = reports.iter().any(
            |report| matches!(&report.outcome, StepOutcome::Failed(existing) if existing == reason),
        );
        if !already_reported {
            let report = source_stability_report(reason.clone());
            if !options.json {
                write!(
                    output,
                    "{}",
                    format_step_report(&report, reports.len() + 1, steps.len() + 1)
                )
                .map_err(|error| format!("write verifier source-stability report: {error}"))?;
            }
            reports.push(report);
        }
    }

    // Recording writes into the very tree the run measured, so a tree that moved
    // under the run has nothing trustworthy left to record.
    if let Some(recordable) = recordable.filter(|_| unstable_sources.is_none()) {
        record_passed_inventories(
            &root,
            &log_dir,
            &steps,
            &recordable,
            options.record_removals,
            output,
        )?;
    }

    let summary = VerifySummary {
        tier: options.tier,
        mode: options.mode,
        duration: started.elapsed(),
        log_dir,
        reports,
    };
    if options.json {
        writeln!(output, "{}", summary.to_json())
            .map_err(|error| format!("write verifier JSON summary: {error}"))?;
    } else {
        writeln!(output)
            .and_then(|()| write!(output, "{}", format_summary(&summary)))
            .map_err(|error| format!("write verifier summary: {error}"))?;
    }

    if summary.passed() {
        Ok(())
    } else {
        Err(summary.failure_message())
    }
}

fn write_indexed_reports(
    output: &mut dyn Write,
    reports: &[(usize, StepReport)],
    total: usize,
    next_index: &mut usize,
    contiguous_only: bool,
) -> Result<(), String> {
    for (index, report) in reports {
        if *index < *next_index {
            continue;
        }
        if contiguous_only && *index != *next_index {
            break;
        }
        write!(output, "{}", format_step_report(report, index + 1, total))
            .map_err(|error| format!("write verifier step report: {error}"))?;
        *next_index = index + 1;
    }
    Ok(())
}

pub(crate) fn should_stop_after_step(
    step: &Step,
    report: &StepReport,
    tier: VerifyTier,
    keep_going: bool,
) -> bool {
    let qualified_acceptance_red =
        step.evidence_policy.is_acceptance_artifact() && report.evidence.is_some();
    report.outcome.blocks_success(tier) && !keep_going && !qualified_acceptance_red
}

#[cfg(test)]
pub(crate) fn run_or_reuse_step(
    step: &Step,
    root: &Path,
    config: &StepRunConfig<'_>,
    cache: Option<StepCacheEntry<'_>>,
) -> Result<StepReport, String> {
    run_or_reuse_step_guarded(step, root, config, cache, None, None)
}

#[cfg(test)]
pub(crate) fn run_or_reuse_step_with_source_identity(
    step: &Step,
    root: &Path,
    config: &StepRunConfig<'_>,
    cache: Option<StepCacheEntry<'_>>,
    expected_source_identity: &str,
) -> Result<StepReport, String> {
    run_or_reuse_step_guarded(
        step,
        root,
        config,
        cache,
        Some(expected_source_identity),
        None,
    )
}

fn run_or_reuse_step_guarded<C: StepCacheAccess>(
    step: &Step,
    root: &Path,
    config: &StepRunConfig<'_>,
    mut cache: Option<C>,
    expected_source_identity: Option<&str>,
    formal_projection: Option<&acacia_validation::CatalogProjection>,
) -> Result<StepReport, String> {
    if let Some(reason) =
        expected_source_identity.and_then(|expected| source_stability_error(root, expected))
    {
        return Ok(step_source_stability_report(step, reason));
    }
    if step.configuration_error().is_some() || step.unavailable_reason().is_some() {
        return step.run(root, config);
    }
    let cache_eligible = step.cache_eligible();
    if cache_eligible {
        if let Some(entry) = &cache {
            if entry.reuse() {
                if let Some(artifact_digests) = step.cache_artifact_digests(root) {
                    if entry.contains_with_artifacts(
                        step.id.as_str(),
                        &step.evidence_policy.descriptor(),
                        &artifact_digests,
                    ) {
                        if let Some(reason) = expected_source_identity
                            .and_then(|expected| source_stability_error(root, expected))
                        {
                            return Ok(step_source_stability_report(step, reason));
                        }
                        if expected_source_identity.is_some() {
                            if let Some(reason) = cache_input_stability_error(
                                root,
                                step,
                                config.timeout,
                                entry.fingerprint(),
                                formal_projection,
                            ) {
                                return Ok(step_source_stability_report(step, reason));
                            }
                        }
                        return Ok(cached_report(step));
                    }
                }
            }
        }
    }
    let mut report = step.run(root, config)?;
    if report.outcome == StepOutcome::Passed {
        if let Some(reason) =
            expected_source_identity.and_then(|expected| source_stability_error(root, expected))
        {
            report.outcome = StepOutcome::Failed(reason);
            report.evidence = None;
            return Ok(report);
        }
    }
    if cache_eligible && report.outcome == StepOutcome::Passed {
        if let Some(entry) = cache.as_ref() {
            if expected_source_identity.is_some() {
                if let Some(reason) = cache_input_stability_error(
                    root,
                    step,
                    config.timeout,
                    entry.fingerprint(),
                    formal_projection,
                ) {
                    report.outcome = StepOutcome::Failed(reason);
                    report.evidence = None;
                    return Ok(report);
                }
            }
        }
    }
    // Write through after each pass so an aborted run keeps its progress.
    if cache_eligible && report.outcome == StepOutcome::Passed {
        if let Some(entry) = cache.as_mut() {
            if let Some(artifact_digests) = step.cache_artifact_digests(root) {
                entry.record_with_artifacts(
                    step.id.as_str(),
                    &step.evidence_policy.descriptor(),
                    artifact_digests,
                );
            }
        }
    }
    Ok(report)
}

fn step_source_stability_report(step: &Step, reason: String) -> StepReport {
    StepReport {
        id: step.id.as_str().to_string(),
        name: step.name.to_string(),
        command: step.command_words(),
        evidence_policy: step.evidence_policy.descriptor(),
        evidence: None,
        duration: Duration::ZERO,
        outcome: StepOutcome::Failed(reason),
        stdout_log: None,
        stderr_log: None,
    }
}

fn source_stability_report(reason: String) -> StepReport {
    StepReport {
        id: "verify.source-stability".to_string(),
        name: "whole-tree source stability".to_string(),
        command: vec!["internal source-stability check".to_string()],
        evidence_policy: "source-stability".to_string(),
        evidence: None,
        duration: Duration::ZERO,
        outcome: StepOutcome::Failed(reason),
        stdout_log: None,
        stderr_log: None,
    }
}

fn cached_report(step: &Step) -> StepReport {
    StepReport {
        id: step.id.as_str().to_string(),
        name: step.name.to_string(),
        command: step.command_words(),
        evidence_policy: step.evidence_policy.descriptor(),
        // Cache entries bind the step identity and policy, but do not preserve
        // captured output. Do not present a cache hit as freshly parsed evidence.
        evidence: None,
        duration: Duration::ZERO,
        outcome: StepOutcome::Cached,
        stdout_log: None,
        stderr_log: None,
    }
}
