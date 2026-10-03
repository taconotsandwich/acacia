use std::collections::BTreeSet;

use super::super::{is_custom_harness, libtest_target};
use crate::cargo_inventory::CargoInventory;
use crate::cargo_selection::{command_selection, custom_harness_command_selection};
use crate::rows::{coverage_partition, EXCLUDED_PACKAGES, NAMED_STEP_PACKAGES};
use crate::verify::Step;

pub(super) fn validate(
    inventory: &CargoInventory,
    steps: &[Step],
) -> Result<BTreeSet<String>, String> {
    let (breadth, named) = coverage_partition(inventory, NAMED_STEP_PACKAGES, EXCLUDED_PACKAGES)?;
    validate_named_step_execution(&named, steps)?;
    Ok(breadth)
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
