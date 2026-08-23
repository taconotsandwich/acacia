use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use super::{
    command_selection, custom_harness_command_selection, CargoCommandSelection,
    CargoTargetSelector, CommandSelection,
};
use crate::verify::verify_steps::all_steps;
use crate::verify::{
    evidence::{CargoTestTarget, EvidencePolicy, LibtestTarget},
    step::Step,
};

#[path = "target_inventory/model.rs"]
mod model;
pub(crate) use model::{
    CargoInventory, FeaturePredicate, InventoryKind, InventoryPackage, InventoryTarget,
};

#[path = "target_inventory/coverage_batches.rs"]
mod coverage_batches;
pub(crate) use coverage_batches::breadth_batch_assignments;

#[path = "target_inventory/generated_catalog.rs"]
mod generated_catalog;

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum ExecutingTarget {
    Library,
    DocTests(String),
    Binary(String),
    IntegrationTest(String),
    CustomHarness(String),
    Example(String),
    Bench(String),
    Unsupported(String),
}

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
                    coverage_batches::validate_coverage_batch_registry(self, &complete_catalog)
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

fn validate_catalog(inventory: &CargoInventory, steps: &[Step]) -> Vec<String> {
    validate_catalog_with(inventory, steps, false)
}

fn validate_handwritten_catalog(inventory: &CargoInventory, steps: &[Step]) -> Vec<String> {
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
        if step.program != "cargo" || step.args.first().copied() != Some("test") {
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

pub(crate) fn enabled_features(
    package_name: &str,
    package: &InventoryPackage,
    selection: &CargoCommandSelection<'_>,
) -> Result<BTreeSet<String>, String> {
    if selection.no_default_features && selection.all_features {
        return Err(
            "Cargo command combines `--no-default-features` and `--all-features`".to_string(),
        );
    }
    let mut enabled = BTreeSet::new();
    if selection.all_features {
        enabled.extend(package.features.keys().cloned());
    } else {
        if !selection.no_default_features && package.features.contains_key("default") {
            enabled.insert("default".to_string());
        }
    }
    for raw in &selection.features {
        for requested in raw.split(|character: char| character == ',' || character.is_whitespace())
        {
            if requested.is_empty() {
                continue;
            }
            if let Some(feature) = requested_local_feature(package_name, package, requested)? {
                enabled.insert(feature.to_owned());
            }
        }
    }
    let mut pending = enabled.iter().cloned().collect::<Vec<_>>();
    while let Some(feature) = pending.pop() {
        for member in package.features.get(&feature).into_iter().flatten() {
            let Some(local) = local_feature_from_manifest_member(package, member) else {
                continue;
            };
            if package.features.contains_key(local) && enabled.insert(local.to_owned()) {
                pending.push(local.to_owned());
            }
        }
    }
    Ok(enabled)
}

fn requested_local_feature<'a>(
    package_name: &str,
    package: &'a InventoryPackage,
    requested: &'a str,
) -> Result<Option<&'a str>, String> {
    let Some((scope, feature)) = requested.split_once('/') else {
        return package
            .features
            .contains_key(requested)
            .then_some(Some(requested))
            .ok_or_else(|| {
                format!("Cargo command requests unknown feature `{requested}` for `{package_name}`")
            });
    };
    if scope.is_empty() || feature.is_empty() {
        return Err(format!(
            "Cargo command requests invalid feature `{requested}` for `{package_name}`"
        ));
    }
    if scope == package_name {
        return package
            .features
            .contains_key(feature)
            .then_some(Some(feature))
            .ok_or_else(|| {
                format!("Cargo command requests unknown feature `{requested}` for `{package_name}`")
            });
    }
    let Some(available) = package.dependency_available_features.get(scope) else {
        return Err(format!(
            "Cargo command dependency feature `{requested}` for `{package_name}` cannot be proven from no-deps metadata"
        ));
    };
    if !available.contains(feature) {
        return Err(format!(
            "Cargo command requests unknown feature `{feature}` for workspace dependency `{scope}`"
        ));
    }
    Ok(package
        .dependency_features
        .get(scope)
        .is_some_and(|optional| *optional)
        .then_some(scope)
        .filter(|local| package.features.contains_key(*local)))
}

fn local_feature_from_manifest_member<'a>(
    package: &'a InventoryPackage,
    member: &'a str,
) -> Option<&'a str> {
    if member.starts_with("dep:") {
        return None;
    }
    let Some((scope, feature)) = member.split_once('/') else {
        return package.features.contains_key(member).then_some(member);
    };
    if feature.is_empty() || scope.ends_with('?') {
        return None;
    }
    package
        .dependency_features
        .get(scope)
        .is_some_and(|optional| *optional)
        .then_some(scope)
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

fn default_executing_targets(
    package: &InventoryPackage,
    enabled: &BTreeSet<String>,
    include_doctests: bool,
) -> BTreeSet<ExecutingTarget> {
    let mut selected = BTreeSet::new();
    for target in &package.targets {
        if !target.tested_by_default || !target.feature_configuration_matches(enabled) {
            continue;
        }
        match resolved_target_identity(target) {
            ResolvedTargetSelection::Selected(executing)
            | ResolvedTargetSelection::Unsupported(executing) => {
                selected.insert(executing);
            }
            ResolvedTargetSelection::NotSelected => {}
        }
        if include_doctests && target.kind == InventoryKind::Library && target.doctest {
            selected.insert(ExecutingTarget::DocTests(target.name.clone()));
        }
    }
    selected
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

fn explicitly_selected_targets(
    package: &InventoryPackage,
    enabled: &BTreeSet<String>,
    selection: &CargoCommandSelection<'_>,
) -> Vec<ExecutingTarget> {
    let mut selected = BTreeSet::new();
    for selector in &selection.targets {
        for target in &package.targets {
            if !target.feature_configuration_matches(enabled) {
                continue;
            }
            match resolved_target(selector, target) {
                ResolvedTargetSelection::Selected(executing) => {
                    selected.insert(executing);
                }
                ResolvedTargetSelection::NotSelected | ResolvedTargetSelection::Unsupported(_) => {}
            }
        }
    }
    selected.into_iter().collect()
}

pub(crate) fn target_selected_by(
    selector: &CargoTargetSelector<'_>,
    target: &InventoryTarget,
) -> bool {
    matches!(
        resolved_target(selector, target),
        ResolvedTargetSelection::Selected(_)
    )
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

enum ResolvedTargetSelection {
    NotSelected,
    Selected(ExecutingTarget),
    Unsupported(ExecutingTarget),
}

fn resolved_target(
    selector: &CargoTargetSelector<'_>,
    target: &InventoryTarget,
) -> ResolvedTargetSelection {
    match (selector, &target.kind) {
        (CargoTargetSelector::Lib, InventoryKind::Library) => {
            ResolvedTargetSelection::Selected(ExecutingTarget::Library)
        }
        (CargoTargetSelector::Doc, InventoryKind::Library) if target.doctest => {
            ResolvedTargetSelection::Selected(ExecutingTarget::DocTests(target.name.clone()))
        }
        (CargoTargetSelector::Bin(name), InventoryKind::Binary) if target.name == *name => {
            ResolvedTargetSelection::Selected(ExecutingTarget::Binary(target.name.clone()))
        }
        (CargoTargetSelector::Bins, InventoryKind::Binary) => {
            ResolvedTargetSelection::Selected(ExecutingTarget::Binary(target.name.clone()))
        }
        (CargoTargetSelector::IntegrationTest(name), InventoryKind::IntegrationTest)
            if target.name == *name =>
        {
            ResolvedTargetSelection::Selected(ExecutingTarget::IntegrationTest(target.name.clone()))
        }
        (CargoTargetSelector::IntegrationTest(name), InventoryKind::CustomHarness)
            if target.name == *name =>
        {
            ResolvedTargetSelection::Selected(ExecutingTarget::CustomHarness(target.name.clone()))
        }
        (CargoTargetSelector::Tests, _) if target.tested_by_default => {
            resolved_target_identity(target)
        }
        (CargoTargetSelector::Example(name), InventoryKind::Example) if target.name == *name => {
            ResolvedTargetSelection::Selected(ExecutingTarget::Example(target.name.clone()))
        }
        (CargoTargetSelector::Examples, InventoryKind::Example) => {
            ResolvedTargetSelection::Selected(ExecutingTarget::Example(target.name.clone()))
        }
        (CargoTargetSelector::Bench(name), InventoryKind::Bench) if target.name == *name => {
            ResolvedTargetSelection::Selected(ExecutingTarget::Bench(target.name.clone()))
        }
        (CargoTargetSelector::Benches, _) if target.benched_by_default => {
            resolved_target_identity(target)
        }
        (CargoTargetSelector::AllTargets, _) => resolved_target_identity(target),
        _ => ResolvedTargetSelection::NotSelected,
    }
}

fn resolved_target_identity(target: &InventoryTarget) -> ResolvedTargetSelection {
    let identity = match &target.kind {
        InventoryKind::Library => ExecutingTarget::Library,
        InventoryKind::Binary => ExecutingTarget::Binary(target.name.clone()),
        InventoryKind::IntegrationTest => ExecutingTarget::IntegrationTest(target.name.clone()),
        InventoryKind::CustomHarness => ExecutingTarget::CustomHarness(target.name.clone()),
        InventoryKind::Example => ExecutingTarget::Example(target.name.clone()),
        InventoryKind::Bench => ExecutingTarget::Bench(target.name.clone()),
        InventoryKind::CustomBuild => return ResolvedTargetSelection::NotSelected,
        InventoryKind::Unsupported(kind) => {
            return ResolvedTargetSelection::Unsupported(ExecutingTarget::Unsupported(format!(
                "{}:{kind}",
                target.name
            )))
        }
    };
    ResolvedTargetSelection::Selected(identity)
}

fn target_identity(target: &InventoryTarget) -> Option<ExecutingTarget> {
    match resolved_target_identity(target) {
        ResolvedTargetSelection::Selected(target)
        | ResolvedTargetSelection::Unsupported(target) => Some(target),
        ResolvedTargetSelection::NotSelected => None,
    }
}

#[path = "target_inventory/omissions.rs"]
mod omissions;

#[cfg(test)]
#[path = "../../../../tests/verify/evidence/configuration/selection/target_inventory/mod.rs"]
mod tests;
