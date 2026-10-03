use super::*;
use crate::step_catalog::CoverageTarget;

pub(super) fn validate_deferred_target_ledger(
    inventory: &CargoInventory,
    steps: &[Step],
) -> Vec<String> {
    crate::step_catalog::validate_deferred_target_ledger(
        inventory,
        &covered_targets(inventory, steps),
    )
}

fn covered_targets(inventory: &CargoInventory, steps: &[Step]) -> BTreeSet<CoverageTarget> {
    let mut covered = BTreeSet::new();
    for step in steps {
        if step.program != "cargo"
            || !crate::verify::evidence::is_test_command(step.program, &step.args)
            || (libtest_target(&step.evidence_policy).is_none()
                && !is_custom_harness(&step.evidence_policy))
        {
            continue;
        }
        let selection = if is_custom_harness(&step.evidence_policy) {
            custom_harness_command_selection(&step.args)
        } else {
            command_selection(&step.args)
        };
        let Ok(selection) = selection else {
            continue;
        };
        let package_names = selection
            .cargo
            .packages
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        if package_names.len() != 1 {
            continue;
        }
        let package_name = *package_names.first().expect("one package");
        let Some(package) = inventory.packages.get(package_name) else {
            continue;
        };
        let Ok(enabled) = enabled_features(package_name, package, &selection.cargo) else {
            continue;
        };
        let targets = if selection.cargo.targets.is_empty() {
            default_executing_targets(package, &enabled, !selection.filter_before_harness)
                .into_iter()
                .collect()
        } else {
            explicitly_selected_targets(package, &enabled, &selection.cargo)
        };
        covered.extend(
            targets
                .into_iter()
                .map(|target| CoverageTarget::executed(package_name, package, target)),
        );
    }
    covered
}
