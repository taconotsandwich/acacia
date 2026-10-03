#[path = "target_inventory/catalog.rs"]
mod catalog;
use catalog::{validate_catalog, validate_handwritten_catalog};

use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use crate::cargo_inventory::{
    CargoInventory, FeaturePredicate, InventoryKind, InventoryPackage, InventoryTarget,
};
use crate::cargo_selection::{
    command_selection, custom_harness_command_selection, default_executing_targets,
    enabled_features, explicitly_selected_targets, resolved_target, target_identity,
    CargoCommandSelection, CommandSelection, ExecutingTarget, ResolvedTargetSelection,
};
#[cfg(test)]
use crate::cargo_selection::{target_selected_by, CargoTargetSelector};
use crate::cargo_target::CargoTestTarget;
use crate::verify::verify_steps::all_steps;
use crate::verify::{
    evidence::{EvidencePolicy, LibtestTarget},
    step::Step,
};

#[path = "target_inventory/package_coverage.rs"]
mod package_coverage;

#[path = "target_inventory/generated_catalog.rs"]
mod generated_catalog;

pub(crate) fn validate_cargo_test_catalog(root: &Path, steps: &[Step]) -> Result<(), String> {
    let inventory = CargoInventory::workspace(root)?;
    inventory.validate_test_catalog(steps)
}

impl CargoInventory {
    pub(crate) fn validate_test_catalog(&self, steps: &[Step]) -> Result<(), String> {
        let mut errors = validate_handwritten_catalog(self, steps);
        if errors.is_empty() {
            let complete_catalog = all_steps();
            errors.extend(validate_handwritten_catalog(self, &complete_catalog));
            if errors.is_empty() {
                errors.extend(omissions::validate_deferred_target_ledger(
                    self,
                    &complete_catalog,
                ));
            }
            if errors.is_empty() {
                if let Err(error) =
                    package_coverage::validate_package_coverage(self, &complete_catalog)
                {
                    errors.push(error);
                }
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "Cargo test target inventory mismatches:\n{}",
                errors.join("\n")
            ))
        }
    }
}

fn libtest_target(policy: &EvidencePolicy) -> Option<&LibtestTarget> {
    match policy {
        EvidencePolicy::LibtestTarget(target) => Some(target),
        EvidencePolicy::RequiredCapability(required) => libtest_target(&required.oracle),
        _ => None,
    }
}

fn is_custom_harness(policy: &EvidencePolicy) -> bool {
    match policy {
        EvidencePolicy::AcceptanceArtifact(_) => true,
        EvidencePolicy::RequiredCapability(required) => is_custom_harness(&required.oracle),
        _ => false,
    }
}

fn validate_libtest_target(
    step: &Step,
    package_name: &str,
    package: &InventoryPackage,
    enabled: &BTreeSet<String>,
    selection: &CommandSelection<'_>,
    target: &LibtestTarget,
    errors: &mut Vec<String>,
) {
    for suite in &target.required_suites {
        if suite.package != package_name {
            errors.push(format!(
                "{}: suite package `{}` does not match Cargo package `{package_name}`",
                step.id.as_str(),
                suite.package
            ));
            continue;
        }
        match resolve_suite_target(package, suite.target) {
            Ok(metadata_target) => {
                if !metadata_target.required_features.is_subset(enabled) {
                    errors.push(format!(
                        "{}: suite {} requires features {:?}, enabled features are {enabled:?}",
                        step.id.as_str(),
                        suite.target.descriptor(),
                        metadata_target.required_features
                    ));
                }
                if let Some(predicate) = metadata_target
                    .source_feature_gate
                    .as_ref()
                    .filter(|predicate| !predicate.matches(enabled))
                {
                    errors.push(format!(
                        "{}: suite {} is disabled by source feature cfg `{}`, enabled features are {enabled:?}",
                        step.id.as_str(),
                        suite.target.descriptor(),
                        predicate.canonical()
                    ));
                }
            }
            Err(error) => errors.push(format!("{}: {error}", step.id.as_str())),
        }
    }
    let claimed = target
        .required_suites
        .iter()
        .filter_map(|suite| suite_identity(suite.target))
        .collect::<BTreeSet<_>>();
    if !selection.cargo.targets.is_empty() {
        let selected = explicitly_selected_targets(package, enabled, &selection.cargo)
            .into_iter()
            .collect::<BTreeSet<_>>();
        validate_selected_suite_identities(
            step,
            "explicit Cargo target selection",
            "unclaimed targets",
            &selected,
            &claimed,
            errors,
        );
    } else if target.selection.package_wide {
        let selected =
            default_executing_targets(package, enabled, !selection.filter_before_harness);
        validate_selected_suite_identities(
            step,
            "package-wide Cargo selection",
            "uncovered targets",
            &selected,
            &claimed,
            errors,
        );
    }
}

fn validate_selected_suite_identities(
    step: &Step,
    selection: &str,
    missing_description: &str,
    selected: &BTreeSet<ExecutingTarget>,
    claimed: &BTreeSet<ExecutingTarget>,
    errors: &mut Vec<String>,
) {
    let missing = selected.difference(claimed).cloned().collect::<Vec<_>>();
    let extra = claimed.difference(selected).cloned().collect::<Vec<_>>();
    if !missing.is_empty() || !extra.is_empty() {
        errors.push(format!(
            "{}: {selection} has {missing_description} {missing:?} and non-selected claims {extra:?}",
            step.id.as_str()
        ));
    }
}

fn resolve_suite_target(
    package: &InventoryPackage,
    suite: CargoTestTarget,
) -> Result<&InventoryTarget, String> {
    let matched = package.targets.iter().find(|target| match suite {
        CargoTestTarget::Lib => target.kind == InventoryKind::Library,
        CargoTestTarget::Bin(name) => target.kind == InventoryKind::Binary && target.name == name,
        CargoTestTarget::IntegrationTest(name) => {
            matches!(
                &target.kind,
                InventoryKind::IntegrationTest | InventoryKind::CustomHarness
            ) && target.name == name
        }
        CargoTestTarget::DocTests(name) => {
            target.kind == InventoryKind::Library && target.name == name && target.doctest
        }
        CargoTestTarget::Default => false,
    });
    let Some(target) = matched else {
        return Err(format!(
            "Cargo metadata has no target matching {}",
            suite.descriptor()
        ));
    };
    if !matches!(suite, CargoTestTarget::DocTests(_)) && !target.uses_libtest_harness {
        return Err(format!(
            "Cargo target `{}` uses a custom harness, not libtest",
            suite.descriptor()
        ));
    }
    Ok(target)
}

fn suite_identity(target: CargoTestTarget) -> Option<ExecutingTarget> {
    match target {
        CargoTestTarget::Lib => Some(ExecutingTarget::Library),
        CargoTestTarget::Bin(name) => Some(ExecutingTarget::Binary(name.to_string())),
        CargoTestTarget::IntegrationTest(name) => {
            Some(ExecutingTarget::IntegrationTest(name.to_string()))
        }
        CargoTestTarget::DocTests(name) => Some(ExecutingTarget::DocTests(name.to_string())),
        CargoTestTarget::Default => None,
    }
}

fn validate_custom_harness(
    step: &Step,
    package: &InventoryPackage,
    enabled: &BTreeSet<String>,
    selection: &CargoCommandSelection<'_>,
    errors: &mut Vec<String>,
) {
    let selected = explicitly_selected_targets(package, enabled, selection);
    if selected.len() != 1 || !matches!(selected.first(), Some(ExecutingTarget::CustomHarness(_))) {
        errors.push(format!(
            "{}: canonical acceptance evidence must select exactly one Cargo custom-harness target, selected {selected:?}",
            step.id.as_str()
        ));
    }
}

fn validate_named_selectors(
    step: &Step,
    package: &InventoryPackage,
    enabled: &BTreeSet<String>,
    selection: &CargoCommandSelection<'_>,
    errors: &mut Vec<String>,
) {
    if selection.targets.is_empty() {
        return;
    }
    if selection.targets.iter().any(|selector| {
        package.targets.iter().any(|target| {
            target.feature_configuration_matches(enabled)
                && matches!(
                    resolved_target(selector, target),
                    ResolvedTargetSelection::Unsupported(_)
                )
        })
    }) {
        errors.push(format!(
            "{}: Cargo target selectors include an unsupported metadata target",
            step.id.as_str()
        ));
        return;
    }
    let selected = explicitly_selected_targets(package, enabled, selection);
    if selected.is_empty() {
        errors.push(format!(
            "{}: Cargo target selectors match no reachable metadata target",
            step.id.as_str()
        ));
    }
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum TargetSelectionStatus {
    NotSelected,
    Selected,
    Unsupported,
}

#[cfg(test)]
fn target_selection_status(
    selector: &CargoTargetSelector<'_>,
    target: &InventoryTarget,
) -> TargetSelectionStatus {
    match resolved_target(selector, target) {
        ResolvedTargetSelection::NotSelected => TargetSelectionStatus::NotSelected,
        ResolvedTargetSelection::Selected(_) => TargetSelectionStatus::Selected,
        ResolvedTargetSelection::Unsupported(_) => TargetSelectionStatus::Unsupported,
    }
}

#[path = "target_inventory/omissions.rs"]
mod omissions;

#[cfg(test)]
#[path = "../../../../tests/verify/evidence/configuration/selection/target_inventory/mod.rs"]
mod tests;
