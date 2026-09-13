use super::*;

pub(super) fn validate_catalog(inventory: &CargoInventory, steps: &[Step]) -> Vec<String> {
    validate_catalog_with(inventory, steps, false)
}

pub(super) fn validate_handwritten_catalog(
    inventory: &CargoInventory,
    steps: &[Step],
) -> Vec<String> {
    validate_catalog_with(inventory, steps, true)
}

fn validate_catalog_with(
    inventory: &CargoInventory,
    steps: &[Step],
    skip_generated_breadth: bool,
) -> Vec<String> {
    let mut errors = Vec::new();
    for step in steps {
        if skip_generated_breadth && step.id.as_str().starts_with("breadth.") {
            continue;
        }
        if step.program != "cargo"
            || !crate::verify::evidence::is_test_command(step.program, &step.args)
        {
            continue;
        }
        let selection = match if is_custom_harness(&step.evidence_policy) {
            custom_harness_command_selection(&step.args)
        } else {
            command_selection(&step.args)
        } {
            Ok(selection) => selection,
            Err(error) => {
                errors.push(format!("{}: {error}", step.id.as_str()));
                continue;
            }
        };
        validate_cargo_test_step(inventory, step, &selection, &mut errors);
    }
    errors
}

fn validate_cargo_test_step(
    inventory: &CargoInventory,
    step: &Step,
    selection: &CommandSelection<'_>,
    errors: &mut Vec<String>,
) {
    let package_names = selection
        .cargo
        .packages
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();
    if package_names.len() != 1 || package_names.len() != selection.cargo.packages.len() {
        errors.push(format!(
            "{}: Cargo test inventory requires one exact package, found {package_names:?}",
            step.id.as_str()
        ));
        return;
    }
    let package_name = *package_names.first().expect("one package");
    let Some(package) = inventory.packages.get(package_name) else {
        errors.push(format!(
            "{}: Cargo metadata has no workspace package `{package_name}`",
            step.id.as_str()
        ));
        return;
    };
    let enabled = match enabled_features(package_name, package, &selection.cargo) {
        Ok(enabled) => enabled,
        Err(error) => {
            errors.push(format!("{}: {error}", step.id.as_str()));
            return;
        }
    };
    match libtest_target(&step.evidence_policy) {
        Some(target) => validate_libtest_target(
            step,
            package_name,
            package,
            &enabled,
            selection,
            target,
            errors,
        ),
        None if is_custom_harness(&step.evidence_policy) => {
            validate_custom_harness(step, package, &enabled, &selection.cargo, errors)
        }
        None => validate_named_selectors(step, package, &enabled, &selection.cargo, errors),
    }
}
