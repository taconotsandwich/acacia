use std::path::Path;
use std::time::{Duration, Instant};

use crate::workspace_root;

use super::{
    cache::{working_tree_fingerprint, StepCache},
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

    // A None fingerprint (any git failure) disables caching without aborting the run.
    let mut cache = if options.no_cache {
        None
    } else {
        working_tree_fingerprint(&root).map(|fingerprint| StepCache::load(&root, fingerprint))
    };

    // Compile the tier's binaries untimed up front so each step's timeout only
    // ever measures execution, never a cold-cache compile.
    if !options.no_prewarm {
        let commands = prewarm_commands(&steps, |step| {
            let already_passed =
                !step.no_cache && cache.as_ref().is_some_and(|seen| seen.contains(step.name));
            already_passed || step.unavailable_reason().is_some()
        });
        if !commands.is_empty() {
            run_prewarm(&commands, &root, &log_dir, options.json);
        }
    }

    let started = Instant::now();
    let mut reports = Vec::new();

    for (index, step) in steps.iter().enumerate() {
        let report = run_or_reuse_step(
            step,
            &root,
            &StepRunConfig {
                index,
                timeout: options.effective_timeout(step),
                log_dir: Some(&log_dir),
            },
            cache.as_mut(),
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

pub(crate) fn run_or_reuse_step(
    step: &Step,
    root: &Path,
    config: &StepRunConfig<'_>,
    cache: Option<&mut StepCache>,
) -> Result<StepReport, String> {
    let cache_eligible = !step.no_cache;
    if cache_eligible {
        if let Some(cache) = &cache {
            if cache.contains(step.name) {
                return Ok(cached_report(step));
            }
        }
    }
    let report = step.run(root, config)?;
    // Write through after each pass so an aborted run keeps its progress.
    if cache_eligible && report.outcome == StepOutcome::Passed {
        if let Some(cache) = cache {
            cache.record(step.name);
            cache.save();
        }
    }
    Ok(report)
}

fn cached_report(step: &Step) -> StepReport {
    StepReport {
        name: step.name.to_string(),
        command: step.command_words(),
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
        "Usage: just check [tier] [-- <options>]\n\nDefault tier: fast\n\nOptions passed after --:\n  --only <text>      Include matching steps\n  --skip <text>      Exclude matching steps\n  --timeout <secs>   Override every step timeout\n  --json             Emit machine-readable output\n  --keep-going       Continue after a failed step\n  --no-cache         Ignore the same-tree resume cache\n  --no-prewarm       Skip the compile prewarm phase\n  --log-dir <path>   Store logs in a custom directory\n\n",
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
            "  - {}\n",
            step.display_with_timeout(options.effective_timeout(step))
        ));
    }
    output
}
