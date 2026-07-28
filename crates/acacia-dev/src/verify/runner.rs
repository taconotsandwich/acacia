use std::collections::BTreeSet;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::workspace_root;

use super::{
    cache::{
        inherited_environment_identity, qualification_implementation_identity, FingerprintMemo,
        StepCache, StepCacheEntry, ToolIdentityMemo,
    },
    inputs::step_pathspecs,
    options::{
        default_log_dir, filter_steps, verify_plan_json, VerifyMode, VerifyOptions, VerifyTier,
    },
    prewarm::{prewarm_commands, run_prewarm},
    report::{print_step_report, print_summary, StepOutcome, StepReport, VerifySummary},
    step::{Step, StepRunConfig},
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
    print!("{}", format_tier_catalog());
    Ok(())
}

fn run(args: Vec<String>, mode: VerifyMode) -> Result<(), String> {
    let options = match mode {
        VerifyMode::Check => VerifyOptions::parse(args)?,
        VerifyMode::Plan => VerifyOptions::parse_plan(args)?,
    };
    if options.help {
        let help = match mode {
            VerifyMode::Check => format_check_help(),
            VerifyMode::Plan => format_plan_help(),
        };
        print!("{help}");
        return Ok(());
    }

    let steps = filter_steps(options.tier.steps(), &options.only, &options.skip)?;
    validate_steps(&steps)?;
    if options.json {
        println!("{}", verify_plan_json(options.tier, &steps, &options));
    } else if let Some(plan) = format_plan_if_requested(options.tier, &steps, &options) {
        print!("{plan}");
    }
    if options.mode == VerifyMode::Plan {
        return Ok(());
    }

    let root = workspace_root()?;
    let log_dir = options
        .log_dir
        .clone()
        .unwrap_or_else(|| default_log_dir(&root, options.tier));
    std::fs::create_dir_all(&log_dir)
        .map_err(|err| format!("create verifier log dir {}: {err}", log_dir.display()))?;

    let mut cache = (!options.no_cache).then(|| StepCache::load(&root));
    let fingerprints = step_fingerprints(&root, &steps, cache.is_some());
    // --all keeps the cache open for writing and only stops it answering, so a
    // full run leaves every step warm; --no-cache still neither reads nor writes.
    let reuse_recorded = !options.all;

    // Compile the tier's binaries untimed up front so each step's timeout only
    // ever measures execution, never a cold-cache compile.
    if !options.no_prewarm {
        let reusable =
            reusable_step_names(&root, &steps, &fingerprints, cache.as_ref(), reuse_recorded);
        let commands = prewarm_commands(&steps, |step| {
            reusable.contains(step.name) || step.unavailable_reason().is_some()
        });
        if !commands.is_empty() {
            run_prewarm(&commands, &root, &log_dir, options.json)?;
        }
    }

    let started = Instant::now();
    let mut reports = Vec::new();

    for (index, step) in steps.iter().enumerate() {
        let entry =
            cache
                .as_mut()
                .zip(fingerprints[index].as_deref())
                .map(|(cache, fingerprint)| StepCacheEntry {
                    cache,
                    fingerprint,
                    reuse: reuse_recorded,
                });
        let report = run_or_reuse_step(
            step,
            &root,
            &StepRunConfig {
                index,
                timeout: options.effective_timeout(step),
                log_dir: Some(&log_dir),
            },
            entry,
        )?;
        if !options.json {
            print_step_report(&report, index + 1, steps.len());
        }
        let stop = report.outcome.blocks_success(options.tier) && !options.keep_going;
        reports.push(report);
        if stop {
            break;
        }
    }

    let summary = VerifySummary {
        tier: options.tier,
        duration: started.elapsed(),
        log_dir,
        reports,
    };
    if options.json {
        println!("{}", summary.to_json());
    } else {
        print_summary(&summary);
    }

    if summary.passed() {
        Ok(())
    } else {
        Err(summary.failure_message())
    }
}

fn validate_steps(steps: &[Step]) -> Result<(), String> {
    let mut ids = BTreeSet::new();
    for step in steps {
        if !ids.insert(step.id.as_str()) {
            return Err(format!("duplicate verifier step ID `{}`", step.id.as_str()));
        }
        if let Some(reason) = step.configuration_error() {
            return Err(format!("{} ({}): {reason}", step.name, step.id.as_str()));
        }
    }
    Ok(())
}

pub(crate) fn run_or_reuse_step(
    step: &Step,
    root: &Path,
    config: &StepRunConfig<'_>,
    cache: Option<StepCacheEntry<'_>>,
) -> Result<StepReport, String> {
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
                        return Ok(cached_report(step));
                    }
                }
            }
        }
    }
    let report = step.run(root, config)?;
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

// A None fingerprint (any git failure) leaves that step uncached without
// aborting the run. Steps sharing a pathspec set share one memoized git scan,
// so a tier of same-closure steps still costs a single scoped scan.
fn step_fingerprints(root: &Path, steps: &[Step], enabled: bool) -> Vec<Option<String>> {
    if !enabled {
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
            let overridden = step
                .env
                .iter()
                .map(|(key, _)| *key)
                .chain(step.workspace_env.iter().map(|(key, _)| *key))
                .collect::<Vec<_>>();
            let salt = format!(
                "{}\nqualification-implementation={}\n{}\n{}",
                step.fingerprint_salt(),
                qualification_implementation,
                tools.identity(step.program),
                inherited_environment_identity(step.program, &overridden)
            );
            memo.fingerprint(root, pathspecs, &salt)
        })
        .collect()
}

// Under --all every step runs, so none may count as reusable: each one still
// needs its prewarm compile kept out of its own timeout.
pub(crate) fn reusable_step_names<'a>(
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
        .map(|(step, _)| step.name)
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

pub(crate) fn format_tier_catalog() -> String {
    let tiers = VerifyTier::ALL
        .iter()
        .copied()
        .map(|tier| (tier, tier.steps().len()))
        .filter(|(_, step_count)| *step_count > 0)
        .collect::<Vec<_>>();
    let name_width = tiers
        .iter()
        .map(|(tier, _)| tier.name().len())
        .max()
        .unwrap_or_default();
    let mut output = String::from("Tiers:\n");
    for (tier, count) in tiers {
        let noun = if count == 1 { "step " } else { "steps" };
        output.push_str(&format!(
            "  {:name_width$}  {:>2} {noun}  {}\n",
            tier.name(),
            count,
            tier.description()
        ));
    }
    output
}

pub(crate) fn format_check_help() -> String {
    let mut output = String::from(
        "Usage: just check [tier] [-- <options>]\n\nDefault tier: fast\n\nOptions passed after --:\n  --only <text>      Include matching steps\n  --skip <text>      Exclude matching steps\n  --timeout <secs>   Override every step timeout\n  --json             Emit machine-readable output\n  --keep-going       Continue after a failed step\n  --all              Re-run every step and refresh the cache\n  --no-cache         Ignore the same-tree resume cache\n  --no-prewarm       Skip the compile prewarm phase\n  --log-dir <path>   Store logs in a custom directory\n\n",
    );
    output.push_str(&format_tier_catalog());
    output
}

pub(crate) fn format_plan_help() -> String {
    let mut output = String::from(
        "Usage: just plan [tier] [-- <filters>]\n\nDefault tier: fast\n\nFilters passed after --:\n  --only <text>      Include matching steps\n  --skip <text>      Exclude matching steps\n  --timeout <secs>   Override every step timeout\n  --json             Emit machine-readable output\n\n",
    );
    output.push_str(&format_tier_catalog());
    output
}

pub(crate) fn format_plan_if_requested(
    tier: VerifyTier,
    steps: &[Step],
    options: &VerifyOptions,
) -> Option<String> {
    (options.mode == VerifyMode::Plan).then(|| format_tier_plan(tier, steps, options))
}

fn format_tier_plan(tier: VerifyTier, steps: &[Step], options: &VerifyOptions) -> String {
    let noun = if steps.len() == 1 { "step" } else { "steps" };
    let mut output = format!("{} ({} {noun}):\n", tier.name(), steps.len());
    for step in steps {
        output.push_str(&format!(
            "  - {}: {}\n",
            step.id.as_str(),
            step.display_with_timeout(options.effective_timeout(step))
        ));
    }
    output
}
