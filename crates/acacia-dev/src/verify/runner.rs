use std::time::Instant;

use crate::{
    actions::{actions_json, print_actions},
    workspace_root,
};

use super::{
    options::{default_log_dir, filter_steps, verify_plan_json, VerifyOptions, VerifyTier},
    report::{print_step_report, print_summary, VerifySummary},
    step::{Step, StepRunConfig},
};

pub(crate) fn verify(args: Vec<String>) -> Result<(), String> {
    let options = VerifyOptions::parse(args)?;
    if options.actions {
        if options.json {
            println!("{}", actions_json());
        } else {
            print_actions(false);
        }
        return Ok(());
    }
    if options.help {
        print_verify_help();
        return Ok(());
    }

    let steps = filter_steps(options.tier.steps(), &options.only, &options.skip)?;
    if options.json {
        println!("{}", verify_plan_json(options.tier, &steps, &options));
    } else {
        print_tier_with_options(options.tier, &steps, &options);
    }
    if options.list || options.dry_run {
        return Ok(());
    }

    let root = workspace_root()?;
    let log_dir = options
        .log_dir
        .clone()
        .unwrap_or_else(|| default_log_dir(&root, options.tier));
    std::fs::create_dir_all(&log_dir)
        .map_err(|err| format!("create verifier log dir {}: {err}", log_dir.display()))?;

    let started = Instant::now();
    let mut reports = Vec::new();

    for (index, step) in steps.iter().enumerate() {
        if !options.json {
            println!();
            println!(
                "[{}/{}] {}",
                index + 1,
                steps.len(),
                step.display_with_timeout(options.effective_timeout(step))
            );
        }
        let report = step.run(
            &root,
            &StepRunConfig {
                index,
                timeout: options.effective_timeout(step),
                log_dir: Some(&log_dir),
            },
        )?;
        if !options.json {
            print_step_report(&report);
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

fn print_verify_help() {
    println!("Validation tiers:");
    for tier in VerifyTier::ALL {
        println!("  verify-{}:", tier.name());
        for step in tier.steps() {
            println!("    - {}", step.display());
        }
    }
}

fn print_tier_with_options(tier: VerifyTier, steps: &[Step], options: &VerifyOptions) {
    println!("verify-{}:", tier.name());
    for step in steps {
        println!(
            "  - {}",
            step.display_with_timeout(options.effective_timeout(step))
        );
    }
}
