use std::collections::{BTreeMap, BTreeSet};

use super::super::{
    command_selection, custom_harness_command_selection, is_custom_harness, libtest_target,
};
use super::{valid_package, CargoInventory, CoverageBatch};
use crate::verify::Step;

/// Packages whose test coverage comes from named steps instead of a breadth row.
///
/// Every entry must be executed by at least one named non-breadth `cargo test`
/// step with exact libtest or custom-harness evidence, so the list cannot decay
/// into an unverified allowlist.
const NAMED_STEP_PACKAGES: &[&str] = &[
    "acacia-dev",
    "acacia-editor",
    "acacia-editor-mcp",
    "acacia-editor-runtime",
    "acacia-import-cli",
    "acacia-physics2d",
    "acacia-physics2d-rapier",
    "acacia-physics3d",
    "acacia-physics3d-rapier",
];

/// Packages that claim no test coverage at all, each with a reasoned rationale.
const EXCLUDED_PACKAGES: &[(&str, &str)] = &[];

pub(super) fn validate(
    inventory: &CargoInventory,
    assignments: &BTreeMap<String, CoverageBatch>,
    steps: &[Step],
) -> Result<(), String> {
    let batches = assignments.keys().cloned().collect::<BTreeSet<_>>();
    let named = validated_list(NAMED_STEP_PACKAGES, "named-step coverage list")?;
    let excluded = validated_exclusions(EXCLUDED_PACKAGES)?;
    validate_disjoint(&batches, &named, &excluded)?;
    validate_named_step_execution(&named, steps)?;
    validate_workspace_partition(inventory, &batches, &named, &excluded)
}

fn validated_list(packages: &[&str], label: &str) -> Result<BTreeSet<String>, String> {
    let mut previous: Option<&str> = None;
    let mut validated = BTreeSet::new();
    for package in packages {
        if !valid_package(package) {
            return Err(format!("{label} has a noncanonical package `{package}`"));
        }
        if previous.is_some_and(|previous| previous >= *package) {
            return Err(format!(
                "{label} must be strictly sorted and unique at `{package}`"
            ));
        }
        validated.insert((*package).to_owned());
        previous = Some(package);
    }
    Ok(validated)
}

fn validated_exclusions(rows: &[(&str, &str)]) -> Result<BTreeSet<String>, String> {
    let packages = rows.iter().map(|(package, _)| *package).collect::<Vec<_>>();
    let validated = validated_list(&packages, "package exclusion ledger")?;
    for (package, rationale) in rows {
        let canonical = !rationale.is_empty()
            && *rationale == rationale.trim()
            && !rationale.chars().any(char::is_control)
            && rationale.contains(package)
            && rationale.contains("excluded");
        if !canonical {
            return Err(format!(
                "package exclusion `{package}` requires a canonical subject-specific rationale"
            ));
        }
    }
    Ok(validated)
}

fn validate_disjoint(
    batches: &BTreeSet<String>,
    named: &BTreeSet<String>,
    excluded: &BTreeSet<String>,
) -> Result<(), String> {
    for (left_label, left, right_label, right) in [
        (
            "durable coverage-batch registry",
            batches,
            "named-step coverage list",
            named,
        ),
        (
            "durable coverage-batch registry",
            batches,
            "package exclusion ledger",
            excluded,
        ),
        (
            "named-step coverage list",
            named,
            "package exclusion ledger",
            excluded,
        ),
    ] {
        let shared = left.intersection(right).cloned().collect::<Vec<_>>();
        if !shared.is_empty() {
            return Err(format!(
                "workspace package coverage must claim each package once; the {left_label} and the {right_label} both claim {shared:?}"
            ));
        }
    }
    Ok(())
}

fn validate_named_step_execution(named: &BTreeSet<String>, steps: &[Step]) -> Result<(), String> {
    let executed = executing_named_step_packages(steps);
    let unproven = named.difference(&executed).cloned().collect::<Vec<_>>();
    if !unproven.is_empty() {
        return Err(format!(
            "named-step coverage list claims packages that no named non-breadth cargo test step executes: {unproven:?}"
        ));
    }
    Ok(())
}

fn executing_named_step_packages(steps: &[Step]) -> BTreeSet<String> {
    let mut executed = BTreeSet::new();
    for step in steps {
        if step.id.as_str().starts_with("breadth.")
            || step.program != "cargo"
            || step.args.first().copied() != Some("test")
        {
            continue;
        }
        let custom_harness = is_custom_harness(&step.evidence_policy);
        if !custom_harness && libtest_target(&step.evidence_policy).is_none() {
            continue;
        }
        let selection = if custom_harness {
            custom_harness_command_selection(&step.args)
        } else {
            command_selection(&step.args)
        };
        let Ok(selection) = selection else {
            continue;
        };
        let packages = selection
            .cargo
            .packages
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        if packages.len() != 1 || packages.len() != selection.cargo.packages.len() {
            continue;
        }
        executed.insert((*packages.first().expect("one package")).to_owned());
    }
    executed
}

fn validate_workspace_partition(
    inventory: &CargoInventory,
    batches: &BTreeSet<String>,
    named: &BTreeSet<String>,
    excluded: &BTreeSet<String>,
) -> Result<(), String> {
    let claimed = batches
        .iter()
        .chain(named)
        .chain(excluded)
        .cloned()
        .collect::<BTreeSet<_>>();
    let live = inventory.packages.keys().cloned().collect::<BTreeSet<_>>();
    let unclaimed = live.difference(&claimed).cloned().collect::<Vec<_>>();
    if !unclaimed.is_empty() {
        return Err(format!(
            "every workspace package must be claimed by a coverage batch, the named-step coverage list, or a reasoned exclusion; unclaimed={unclaimed:?}"
        ));
    }
    let stale = claimed.difference(&live).cloned().collect::<Vec<_>>();
    if !stale.is_empty() {
        return Err(format!(
            "workspace package coverage claims packages absent from live Cargo metadata: {stale:?}"
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../../../../tests/verify/evidence/configuration/selection/target_inventory/coverage_batches/partition/mod.rs"]
mod tests;
