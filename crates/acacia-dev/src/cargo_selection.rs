use std::collections::BTreeSet;

use crate::cargo_inventory::{
    CargoInventory, FeaturePredicate, GatedModule, InventoryKind, InventoryPackage,
    InventoryTarget, ModuleTest,
};

#[path = "cargo_selection/command.rs"]
mod command;
pub(crate) use command::{
    cargo_command_selection, command_selection, custom_harness_command_selection,
    CargoCommandSelection, CargoSelectionCommand, CargoTargetSelector, CommandSelection,
};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) enum ExecutingTarget {
    Library,
    DocTests(String),
    Binary(String),
    IntegrationTest(String),
    CustomHarness(String),
    Example(String),
    Bench(String),
    Unsupported(String),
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

pub(crate) fn default_executing_targets(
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

/// Tests of an integration target that a step runs only with features
/// that build them all: the tests of a feature-gated module with the same
/// gate of their own, or the target's other tests with the same gate of
/// their own.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TestGroup<'a> {
    /// The feature-gated module that holds them, by name.
    pub(crate) module: Option<(&'a str, &'a GatedModule)>,
    /// Their own gate, `None` only for a module's tests with none.
    pub(crate) gate: Option<&'a FeaturePredicate>,
    tests: &'a [ModuleTest],
}

impl TestGroup<'_> {
    /// Whether a step that executes the group's target, with `selection`
    /// and the `enabled` features, runs a test of it: the features build
    /// its module, and the step runs the test.
    pub(crate) fn runs(
        &self,
        selection: &CommandSelection<'_>,
        enabled: &BTreeSet<String>,
    ) -> bool {
        self.module
            .is_none_or(|(_, module)| module.predicate.matches(enabled))
            && self
                .tests
                .iter()
                .filter(|test| test.gate.as_ref() == self.gate)
                .any(|test| runs_test(selection, enabled, test))
    }

    /// Its module's name and its gate, in canonical form.
    pub(crate) fn key(&self) -> (Option<String>, Option<String>) {
        (
            self.module.map(|(name, _)| name.to_owned()),
            self.gate.map(FeaturePredicate::canonical),
        )
    }
}

/// The test groups of an integration target. Its tests outside
/// feature-gated modules with no gate of their own run whenever it does,
/// and form none.
pub(crate) fn test_groups(target: &InventoryTarget) -> Vec<TestGroup<'_>> {
    fn gates(tests: &[ModuleTest]) -> BTreeSet<Option<&FeaturePredicate>> {
        tests.iter().map(|test| test.gate.as_ref()).collect()
    }
    let mut groups = Vec::new();
    for (name, module) in &target.module_feature_gates {
        for gate in gates(&module.tests) {
            groups.push(TestGroup {
                module: Some((name, module)),
                gate,
                tests: &module.tests,
            });
        }
    }
    let tests = &target.ungated_tests;
    for gate in gates(tests).into_iter().flatten() {
        groups.push(TestGroup {
            module: None,
            gate: Some(gate),
            tests,
        });
    }
    groups
}

/// Whether a step that executes an integration target, with `selection`
/// and the `enabled` features, runs its test `test` once the module that
/// holds it is built: the features build the test, the step's ignored mode
/// runs it, and its filters select it as libtest does.
pub(crate) fn runs_test(
    selection: &CommandSelection<'_>,
    enabled: &BTreeSet<String>,
    test: &ModuleTest,
) -> bool {
    test.gate
        .as_ref()
        .is_none_or(|predicate| predicate.matches(enabled))
        && if selection.ignored_only {
            test.ignored
        } else {
            selection.include_ignored || !test.ignored
        }
        && selects_test(selection, &test.name)
}

/// Whether libtest runs the test `name` under the filters and skips of
/// `selection`: a filter or skip matches a name it is a substring of, or,
/// with `--exact`, the name it equals.
pub(crate) fn selects_test(selection: &CommandSelection<'_>, name: &str) -> bool {
    let matches = |pattern: &&str| {
        if selection.exact {
            name == *pattern
        } else {
            name.contains(*pattern)
        }
    };
    (selection.filters.is_empty() || selection.filters.iter().any(matches))
        && !selection.skips.iter().any(matches)
}

pub(crate) fn explicitly_selected_targets(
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

pub(crate) enum ResolvedTargetSelection {
    NotSelected,
    Selected(ExecutingTarget),
    Unsupported(ExecutingTarget),
}

pub(crate) fn resolved_target(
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

pub(crate) fn target_identity(target: &InventoryTarget) -> Option<ExecutingTarget> {
    match resolved_target_identity(target) {
        ResolvedTargetSelection::Selected(target)
        | ResolvedTargetSelection::Unsupported(target) => Some(target),
        ResolvedTargetSelection::NotSelected => None,
    }
}

/// Whether a `cargo test` command's `--test` selectors name a custom-harness
/// target of its one package, whose harness reads the arguments after `--`
/// itself.
pub(crate) fn selects_custom_harness(inventory: &CargoInventory, args: &[&str]) -> bool {
    let end = args
        .iter()
        .position(|arg| *arg == "--")
        .unwrap_or(args.len());
    let Ok(selection) = cargo_command_selection(CargoSelectionCommand::Test, &args[..end]) else {
        return false;
    };
    let [package] = selection.cargo.packages.as_slice() else {
        return false;
    };
    let Some(package) = inventory.packages.get(*package) else {
        return false;
    };
    selection.cargo.targets.iter().any(|selector| {
        matches!(selector, CargoTargetSelector::IntegrationTest(name)
        if package.targets.iter().any(|target| {
            target.kind == InventoryKind::CustomHarness && target.name == *name
        }))
    })
}

#[cfg(test)]
#[path = "tests/cargo_selection/mod.rs"]
mod tests;
