use super::super::{
    options::{VerifyMode, VerifyOptions, VerifyTier},
    step::Step,
};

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
        "Usage: just check [tier] [-- <options>]\n\nDefault tier: fast\n\nOptions passed after --:\n  --only <text>      Include matching step IDs\n  --skip <text>      Exclude matching step IDs\n  --timeout <secs>   Override every step timeout\n  --jobs <count>     Cap on concurrently running steps (default: automatic)\n  --json             Emit machine-readable output\n  --keep-going       Continue after a failed step\n  --all              Re-run every step and refresh the cache\n  --no-cache         Ignore the same-tree resume cache\n  --no-prewarm       Skip the compile prewarm phase\n  --log-dir <path>   Store logs in a custom directory\n\n",
    );
    output.push_str(&format_tier_catalog());
    output
}

pub(crate) fn format_plan_help() -> String {
    let mut output = String::from(
        "Usage: just plan [tier] [-- <filters>]\n\nDefault tier: fast\n\nFilters passed after --:\n  --only <text>      Include matching step IDs\n  --skip <text>      Exclude matching step IDs\n  --timeout <secs>   Override every step timeout\n  --jobs <count>     Cap on concurrently running steps (default: automatic)\n  --json             Emit machine-readable output\n\n",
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
