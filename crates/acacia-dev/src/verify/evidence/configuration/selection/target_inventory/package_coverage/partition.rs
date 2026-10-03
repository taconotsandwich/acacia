use std::collections::BTreeSet;

use super::super::{is_custom_harness, libtest_target};
use crate::cargo_inventory::CargoInventory;
use crate::cargo_selection::{command_selection, custom_harness_command_selection};
use crate::rows::{coverage_partition, EXCLUDED_PACKAGES, NAMED_STEP_PACKAGES};
use crate::step_catalog::validate_named_step_execution;
use crate::verify::Step;

pub(super) fn validate(
    inventory: &CargoInventory,
    steps: &[Step],
) -> Result<BTreeSet<String>, String> {
    let (breadth, named) = coverage_partition(inventory, NAMED_STEP_PACKAGES, EXCLUDED_PACKAGES)?;
    validate_named_step_execution(&named, &executing_named_step_packages(steps))?;
    Ok(breadth)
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
