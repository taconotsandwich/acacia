use std::collections::BTreeSet;
use std::io::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::workspace_root;

use super::{
    cache::{
        environment_file_identity, inherited_environment_identity,
        qualification_implementation_identity, whole_tree_source_identity, FingerprintMemo,
        StepCache, StepCacheEntry, ToolIdentityMemo,
    },
    evidence::validate_cargo_test_catalog,
    identity::verifier_source_identity_error,
    initialization::report_initialization_failure,
    inputs::step_pathspecs,
    options::{default_log_dir, verify_plan_json, VerifyMode, VerifyOptions, VerifyTier},
    prewarm::{prewarm_commands, run_prewarm},
    report::{format_step_report, format_summary, StepOutcome, StepReport, VerifySummary},
    run_lock::VerifyRunLock,
    step::{Step, StepRunConfig},
};

#[path = "runner/catalog.rs"]
mod catalog;
#[path = "runner/presentation.rs"]
mod presentation;
use catalog::select_steps;
pub(crate) use presentation::{
    format_check_help, format_plan_help, format_plan_if_requested, format_tier_catalog,
};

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
    }
    let all_steps = VerifyTier::AllAvailable.steps();
    validate_cargo_test_catalog(&root, &all_steps)?;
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

    let mut cache = (!options.no_cache).then(|| StepCache::load(&root));
    let prewarm_fingerprints =
        step_fingerprints(&root, &steps, cache.is_some(), options.timeout_override);
    // --all keeps the cache open for writing and only stops it answering, so a
    // full run leaves every step warm; --no-cache still neither reads nor writes.
    let reuse_recorded = !options.all;

    // Compile the tier's binaries untimed up front so each step's timeout only
    // ever measures execution, never a cold-cache compile.
    if !options.no_prewarm {
        let reusable = reusable_step_ids(
            &root,
            &steps,
            &prewarm_fingerprints,
            cache.as_ref(),
            reuse_recorded,
        );
        let commands = prewarm_commands(&steps, |step| {
            reusable.contains(step.id.as_str()) || step.unavailable_reason().is_some()
        });
        if !commands.is_empty() {
            run_prewarm(&commands, &root, &log_dir, options.json)?;
        }
    }

    let started = Instant::now();
    let mut reports = Vec::new();

    for (index, step) in steps.iter().enumerate() {
        let fingerprint = step_fingerprint(
            &root,
            step,
            cache.is_some(),
            options.effective_timeout(step),
        );
        let entry = cache
            .as_mut()
            .zip(fingerprint.as_deref())
            .map(|(cache, fingerprint)| StepCacheEntry {
                cache,
                fingerprint,
                reuse: reuse_recorded,
            });
        let report = run_or_reuse_step_with_source_identity(
            step,
            &root,
            &StepRunConfig {
                index,
                timeout: options.effective_timeout(step),
                log_dir: Some(&log_dir),
            },
            entry,
            &run_source_identity,
        )?;
        if !options.json {
            write!(
                output,
                "{}",
                format_step_report(&report, index + 1, steps.len())
            )
            .map_err(|error| format!("write verifier step report: {error}"))?;
        }
        let stop = report.outcome.blocks_success(options.tier) && !options.keep_going;
        reports.push(report);
        if stop {
            break;
        }
    }

    if let Some(reason) = source_stability_error(&root, &run_source_identity) {
        let already_reported = reports.iter().any(
            |report| matches!(&report.outcome, StepOutcome::Failed(existing) if existing == &reason),
        );
        if !already_reported {
            let report = source_stability_report(reason);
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

#[cfg(test)]
pub(crate) fn run_or_reuse_step(
    step: &Step,
    root: &Path,
    config: &StepRunConfig<'_>,
    cache: Option<StepCacheEntry<'_>>,
) -> Result<StepReport, String> {
    run_or_reuse_step_guarded(step, root, config, cache, None)
}

pub(crate) fn run_or_reuse_step_with_source_identity(
    step: &Step,
    root: &Path,
    config: &StepRunConfig<'_>,
    cache: Option<StepCacheEntry<'_>>,
    expected_source_identity: &str,
) -> Result<StepReport, String> {
    run_or_reuse_step_guarded(step, root, config, cache, Some(expected_source_identity))
}

fn run_or_reuse_step_guarded(
    step: &Step,
    root: &Path,
    config: &StepRunConfig<'_>,
    cache: Option<StepCacheEntry<'_>>,
    expected_source_identity: Option<&str>,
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
            if entry.reuse {
                if let Some(artifact_digests) = step.cache_artifact_digests(root) {
                    if entry.cache.contains_with_artifacts(
                        step.id.as_str(),
                        &step.evidence_policy.descriptor(),
                        entry.fingerprint,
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
                                entry.fingerprint,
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
                if let Some(reason) =
                    cache_input_stability_error(root, step, config.timeout, entry.fingerprint)
                {
                    report.outcome = StepOutcome::Failed(reason);
                    report.evidence = None;
                    return Ok(report);
                }
            }
        }
    }
    // Write through after each pass so an aborted run keeps its progress.
    if cache_eligible && report.outcome == StepOutcome::Passed {
        if let Some(entry) = cache {
            if let Some(artifact_digests) = step.cache_artifact_digests(root) {
                entry.cache.record_with_artifacts(
                    step.id.as_str(),
                    &step.evidence_policy.descriptor(),
                    entry.fingerprint,
                    artifact_digests,
                );
                entry.cache.save();
            }
        }
    }
    Ok(report)
}

fn source_stability_error(root: &Path, expected: &str) -> Option<String> {
    match whole_tree_source_identity(root) {
        Ok(actual) if actual == expected => None,
        Ok(_) => Some(
            "Git-visible workspace sources changed during the verifier run; discard this run and rerun from a stable tree"
                .to_string(),
        ),
        Err(reason) => Some(format!(
            "could not recheck Git-visible workspace source stability: {reason}"
        )),
    }
}

fn cache_input_stability_error(
    root: &Path,
    step: &Step,
    effective_timeout: Duration,
    expected: &str,
) -> Option<String> {
    match step_fingerprint(root, step, true, effective_timeout) {
        Some(actual) if actual == expected => None,
        Some(_) => Some(format!(
            "cache and provenance inputs for step `{}` changed during the verifier run; discard this run and rerun with stable inputs",
            step.id.as_str()
        )),
        None => Some(format!(
            "could not recheck cache and provenance inputs for step `{}`",
            step.id.as_str()
        )),
    }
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

// A None fingerprint (any git failure) leaves that step uncached without
// aborting the run. Steps sharing a pathspec set share one memoized git scan,
// so a tier of same-closure steps still costs a single scoped scan.
fn step_fingerprints(
    root: &Path,
    steps: &[Step],
    enabled: bool,
    timeout_override: Option<Duration>,
) -> Vec<Option<String>> {
    if !enabled || steps.iter().all(|step| !step.cache_eligible()) {
        return vec![None; steps.len()];
    }
    let pathspecs = step_pathspecs(root, steps);
    let Some(qualification_implementation) = qualification_implementation_identity(root) else {
        return vec![None; steps.len()];
    };
    let mut memo = FingerprintMemo::default();
    let mut tools = ToolIdentityMemo::default();
    steps
        .iter()
        .zip(&pathspecs)
        .map(|(step, pathspecs)| {
            if !step.cache_eligible() {
                return None;
            }
            let overridden = step
                .env
                .iter()
                .map(|(key, _)| *key)
                .chain(step.workspace_env.iter().map(|(key, _)| *key))
                .collect::<Vec<_>>();
            let environment_files =
                environment_file_identity(root, step.program, &step.env, &step.workspace_env)?;
            let salt = format!(
                "{}\nqualification-implementation={}\n{}\n{}\n{}",
                step.fingerprint_salt(timeout_override.unwrap_or(step.timeout)),
                qualification_implementation,
                tools.identity(step.program),
                inherited_environment_identity(step.program, &overridden),
                environment_files,
            );
            memo.fingerprint(root, pathspecs, &salt)
        })
        .collect()
}

pub(crate) fn step_fingerprint(
    root: &Path,
    step: &Step,
    enabled: bool,
    effective_timeout: Duration,
) -> Option<String> {
    step_fingerprints(
        root,
        std::slice::from_ref(step),
        enabled,
        Some(effective_timeout),
    )
    .pop()
    .flatten()
}

// Under --all every step runs, so none may count as reusable: each one still
// needs its prewarm compile kept out of its own timeout.
pub(crate) fn reusable_step_ids<'a>(
    root: &Path,
    steps: &'a [Step],
    fingerprints: &[Option<String>],
    cache: Option<&StepCache>,
    reuse_recorded: bool,
) -> BTreeSet<&'a str> {
    let Some(cache) = cache.filter(|_| reuse_recorded) else {
        return BTreeSet::new();
    };
    steps
        .iter()
        .zip(fingerprints)
        .filter(|(step, fingerprint)| {
            if !step.cache_eligible()
                || step.configuration_error().is_some()
                || step.unavailable_reason().is_some()
            {
                return false;
            }
            let Some(fingerprint) = fingerprint.as_deref() else {
                return false;
            };
            step.cache_artifact_digests(root)
                .is_some_and(|artifact_digests| {
                    cache.contains_with_artifacts(
                        step.id.as_str(),
                        &step.evidence_policy.descriptor(),
                        fingerprint,
                        &artifact_digests,
                    )
                })
        })
        .map(|(step, _)| step.id.as_str())
        .collect()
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
