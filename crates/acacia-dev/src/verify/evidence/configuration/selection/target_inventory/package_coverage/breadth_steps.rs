use std::collections::BTreeSet;

use super::super::libtest_target;
use crate::cargo_selection::command_selection;
use crate::verify::{HostPlatform, Step, StepKind};

pub(super) fn validate(breadth_packages: &BTreeSet<String>, steps: &[Step]) -> Result<(), String> {
    let active = validate_breadth_steps(breadth_packages, steps)?;
    let missing = breadth_packages
        .difference(&active)
        .cloned()
        .collect::<Vec<_>>();
    if !missing.is_empty() {
        return Err(format!(
            "generated breadth steps do not execute every breadth package; missing={missing:?}"
        ));
    }
    Ok(())
}

fn validate_breadth_steps(
    breadth_packages: &BTreeSet<String>,
    steps: &[Step],
) -> Result<BTreeSet<String>, String> {
    let mut active = BTreeSet::new();
    for step in steps {
        if !step.id.as_str().starts_with("breadth.") {
            continue;
        }
        if step.kind != StepKind::HostRequired(HostPlatform::MacOsAarch64) {
            return Err(format!(
                "breadth step `{}` must be scoped to Apple Silicon macOS",
                step.id.as_str()
            ));
        }
        if libtest_target(&step.evidence_policy).is_none() {
            return Err(format!(
                "breadth step `{}` must use existing exact libtest evidence",
                step.id.as_str()
            ));
        }
        let selection = command_selection(&step.args)
            .map_err(|error| format!("breadth step `{}`: {error}", step.id.as_str()))?;
        let packages = selection
            .cargo
            .packages
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        if packages.len() != 1 || packages.len() != selection.cargo.packages.len() {
            return Err(format!(
                "breadth step `{}` must select one exact Cargo package, found {packages:?}",
                step.id.as_str()
            ));
        }
        let package = *packages.first().expect("one package");
        if !breadth_packages.contains(package) {
            return Err(format!(
                "breadth step `{}` selects `{package}`, which is not a breadth package",
                step.id.as_str()
            ));
        }
        let prefix = format!("breadth.{package}");
        if step.id.as_str() != prefix && !step.id.as_str().starts_with(&format!("{prefix}.")) {
            return Err(format!(
                "breadth step `{}` must use `{prefix}` or `{prefix}.<label>` for package `{package}`",
                step.id.as_str()
            ));
        }
        active.insert(package.to_owned());
    }
    Ok(active)
}

#[cfg(test)]
#[path = "../../../../../../tests/verify/evidence/configuration/selection/target_inventory/package_coverage/breadth_steps/mod.rs"]
mod tests;
