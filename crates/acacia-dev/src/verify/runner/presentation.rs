use super::super::{
    options::{VerifyMode, VerifyOptions, VerifyTier},
    step::Step,
};

pub(crate) fn format_tier_catalog() -> String {
    format_tiers(true)
}

fn format_tiers(include_step_counts: bool) -> String {
    let name_width = VerifyTier::ALL
        .iter()
        .map(|tier| tier.name().len())
        .max()
        .unwrap_or_default();
    let mut output = String::from("Tiers:\n");
    for tier in VerifyTier::ALL {
        let step_count = if include_step_counts {
            let count = tier.steps().len();
            if count == 0 {
                continue;
            }
            let noun = if count == 1 { "step " } else { "steps" };
            format!("{count:>2} {noun}  ")
        } else {
            String::new()
        };
        output.push_str(&format!(
            "  {:name_width$}  {step_count}{}\n",
            tier.name(),
            tier.description()
        ));
    }
    output
}

pub(crate) fn format_check_help() -> String {
    let mut output = String::from(
        "Usage: just check [tier] [options]\n\nDefault tier: fast\n\nOptions:\n  --only <text>      Include matching step IDs\n  --skip <text>      Exclude matching step IDs\n  --timeout <secs>   Override every step timeout\n  --jobs <count>     Cap on concurrently running steps (default: automatic)\n  --json             Emit machine-readable output\n  --keep-going       Continue after a failed step\n  --all              Re-run every step and refresh the cache\n  --no-cache         Ignore the same-tree resume cache\n  --no-prewarm       Skip the compile prewarm phase\n  --log-dir <path>   Store logs in a custom directory\n  -h, --help         Show this help\n\n",
    );
    output.push_str(&format_tiers(false));
    output
}

pub(crate) fn format_plan_help() -> String {
    let mut output = String::from(
        "Usage: just plan [tier] [options]\n\nDefault tier: fast\n\nOptions:\n  --only <text>      Include matching step IDs\n  --skip <text>      Exclude matching step IDs\n  --timeout <secs>   Override every step timeout\n  --jobs <count>     Cap on concurrently running steps (default: automatic)\n  --json             Emit machine-readable output\n  -h, --help         Show this help\n\n",
    );
    output.push_str(&format_tiers(false));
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
