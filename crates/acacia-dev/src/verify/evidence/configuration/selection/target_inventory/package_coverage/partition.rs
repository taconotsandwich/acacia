use std::collections::BTreeSet;

use super::super::{
    command_selection, custom_harness_command_selection, is_custom_harness, libtest_target,
};
use super::{valid_package, CargoInventory};
use crate::verify::Step;

/// Packages whose test coverage comes from named steps instead of breadth steps.
///
/// Every entry must be executed by at least one named non-breadth `cargo test`
/// step with exact libtest or custom-harness evidence, so the list cannot decay
/// into an unverified allowlist.
const NAMED_STEP_PACKAGES: &[&str] = &[
    "acacia-dev",
    "acacia-ecs",
    "acacia-editor",
    "acacia-editor-mcp",
    "acacia-editor-play",
    "acacia-editor-runtime",
    "acacia-import-cli",
    "acacia-physics2d",
    "acacia-physics2d-rapier",
    "acacia-physics3d",
    "acacia-physics3d-rapier",
    "acacia-script-rs",
    "acacia-test",
    "acacia-test-derive",
    "acacia-test-host",
    "acacia-test-runner",
    "acacia-video",
    "acacia-winit",
];

/// Packages that claim no test coverage at all, each with a reasoned rationale.
const EXCLUDED_PACKAGES: &[(&str, &str)] = &[];

pub(super) fn validate(
    inventory: &CargoInventory,
    steps: &[Step],
) -> Result<BTreeSet<String>, String> {
    let (breadth, named) = coverage_partition(inventory, NAMED_STEP_PACKAGES, EXCLUDED_PACKAGES)?;
    validate_named_step_execution(&named, steps)?;
    Ok(breadth)
}

pub(super) fn breadth_packages(inventory: &CargoInventory) -> Result<BTreeSet<String>, String> {
    coverage_partition(inventory, NAMED_STEP_PACKAGES, EXCLUDED_PACKAGES)
        .map(|(breadth, _)| breadth)
}

fn coverage_partition(
    inventory: &CargoInventory,
    named_rows: &[&str],
    excluded_rows: &[(&str, &str)],
) -> Result<(BTreeSet<String>, BTreeSet<String>), String> {
    let named = validated_list(named_rows, "named-step coverage list")?;
    let excluded = validated_exclusions(excluded_rows)?;
    validate_disjoint(&named, &excluded)?;
    validate_claims_live(inventory, &named, &excluded)?;
    let breadth = inventory
        .packages
        .keys()
        .filter(|package| !named.contains(*package) && !excluded.contains(*package))
        .cloned()
        .collect();
    Ok((breadth, named))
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

fn validate_disjoint(named: &BTreeSet<String>, excluded: &BTreeSet<String>) -> Result<(), String> {
    let shared = named.intersection(excluded).cloned().collect::<Vec<_>>();
    if !shared.is_empty() {
        return Err(format!(
            "workspace package coverage must claim each package once; the named-step coverage list and the package exclusion ledger both claim {shared:?}"
        ));
    }
    Ok(())
}

fn validate_claims_live(
    inventory: &CargoInventory,
    named: &BTreeSet<String>,
    excluded: &BTreeSet<String>,
) -> Result<(), String> {
    let live = inventory.packages.keys().cloned().collect::<BTreeSet<_>>();
    let stale = named
        .iter()
        .chain(excluded)
        .filter(|package| !live.contains(*package))
        .cloned()
        .collect::<Vec<_>>();
    if !stale.is_empty() {
        return Err(format!(
            "workspace package coverage claims packages absent from live Cargo metadata: {stale:?}"
        ));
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
            || !crate::verify::evidence::is_test_command(step.program, &step.args)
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

#[cfg(test)]
#[path = "../../../../../../tests/verify/evidence/configuration/selection/target_inventory/package_coverage/partition/mod.rs"]
mod tests;
