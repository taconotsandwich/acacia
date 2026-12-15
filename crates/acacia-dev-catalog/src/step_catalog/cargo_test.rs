//! What a cargo test step runs: its one package and the targets it executes,
//! read from its command and the workspace's Cargo metadata.

use std::collections::{BTreeMap, BTreeSet};

use crate::cargo_inventory::{CargoInventory, InventoryPackage};
use crate::cargo_selection::{
    CargoCommandSelection, CargoTargetSelector, CommandSelection, ExecutingTarget, ResolvedTargetSelection,
    command_selection, custom_harness_command_selection, default_executing_targets, enabled_features,
    explicitly_selected_targets, resolved_target, selects_custom_harness, test_groups,
};

use super::{
    CatalogStep,
    omissions::{executing_target_label, target_matches},
};

/// A `cargo test` or `cargo nextest run` step's package and the targets it
/// executes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CargoTest {
    pub package: String,
    /// Whether it runs one custom-harness target, which reads the arguments
    /// after `--` itself.
    pub custom: bool,
    pub targets: BTreeSet<ExecutingTarget>,
    /// The test groups of its integration targets that it runs a test of.
    pub test_groups: BTreeSet<GroupKey>,
}

/// A test group as (target, module, gate), the latter two as
/// [`TestGroup::key`](crate::cargo_selection::TestGroup::key) has them.
pub type GroupKey = (String, Option<String>, Option<String>);

/// What a cargo test step runs, or why the workspace cannot run it as
/// written; `None` for any other step.
pub(super) fn cargo_test(inventory: &CargoInventory, step: &CatalogStep) -> Option<Result<CargoTest, Vec<String>>> {
    let args = step.args();
    if step.program() != "cargo" || !matches!(args.as_slice(), ["test", ..] | ["nextest", "run", ..]) {
        return None;
    }
    Some(classify(inventory, step, &args).map_err(|errors| {
        errors
            .into_iter()
            .map(|error| format!("{}: {error}", step.id))
            .collect()
    }))
}

/// The test-bearing cargo test steps by id, or every cargo test step's
/// errors.
pub fn cargo_tests<'a>(
    inventory: &CargoInventory,
    steps: &'a [CatalogStep],
) -> Result<BTreeMap<&'a str, CargoTest>, Vec<String>> {
    let mut tests = BTreeMap::new();
    let mut errors = Vec::new();
    for step in steps {
        match cargo_test(inventory, step) {
            Some(Ok(test)) => {
                if step.is_test_bearing() {
                    tests.insert(step.id.as_str(), test);
                }
            }
            Some(Err(step_errors)) => errors.extend(step_errors),
            None => {}
        }
    }
    if errors.is_empty() { Ok(tests) } else { Err(errors) }
}

fn classify(inventory: &CargoInventory, step: &CatalogStep, args: &[&str]) -> Result<CargoTest, Vec<String>> {
    let custom = selects_custom_harness(inventory, args);
    let selection = if custom {
        custom_harness_command_selection(args)
    } else {
        command_selection(args)
    }
    .map_err(|error| vec![error.to_string()])?;
    let cargo = &selection.cargo;
    if cargo.workspace || cargo.all_packages || !cargo.excludes.is_empty() {
        return Err(vec![
            "Cargo test inventory rejects workspace or exclusion selection".to_owned(),
        ]);
    }
    if cargo.manifest_path.is_some()
        || !cargo.configs.is_empty()
        || cargo.lockfile_path.is_some()
        || !cargo.unstable_options.is_empty()
    {
        return Err(vec![
            "Cargo test inventory rejects source or lockfile overrides".to_owned(),
        ]);
    }
    let [package_name] = cargo.packages.as_slice() else {
        let found = cargo.packages.iter().copied().collect::<BTreeSet<_>>();
        return Err(vec![format!(
            "Cargo test inventory requires one exact package, found {found:?}"
        )]);
    };
    let package = inventory
        .packages
        .get(*package_name)
        .ok_or_else(|| vec![format!("Cargo metadata has no workspace package `{package_name}`")])?;
    let enabled = enabled_features(package_name, package, cargo).map_err(|error| vec![error.to_string()])?;
    let targets = if custom {
        let selected = explicitly_selected_targets(package, &enabled, cargo);
        let [ExecutingTarget::CustomHarness(name)] = selected.as_slice() else {
            return Err(vec![format!(
                "a custom-harness step must select exactly one Cargo custom-harness target, selected {selected:?}"
            )]);
        };
        if let Some(kind) = step
            .kind
            .as_deref()
            .filter(|kind| matches!(*kind, "libtest" | "nextest"))
        {
            return Err(vec![format!(
                "Cargo target `test:{name}` uses a custom harness, not {kind}"
            )]);
        }
        selected.into_iter().collect()
    } else if cargo.targets.is_empty() {
        default_executing_targets(package, &enabled, !selection.filter_before_harness)
    } else {
        named_targets(package, &enabled, cargo)?
    };
    if step.is_test_bearing() && !custom {
        let errors = targets
            .iter()
            .filter_map(|target| not_libtest(package, target))
            .collect::<Vec<_>>();
        if !errors.is_empty() {
            return Err(errors);
        }
    }
    // A failing test stops neither the targets after it nor, under nextest, the
    // tests after it: a red step names every test that failed.
    if step.is_test_bearing() && !cargo.execution_flags.contains(&"--no-fail-fast") {
        if args.first() == Some(&"nextest") {
            return Err(vec![
                "nextest runs without `--no-fail-fast`, so its first failing test cancels the rest".to_owned(),
            ]);
        }
        if targets.len() > 1 {
            return Err(vec![format!(
                "runs {} test targets without `--no-fail-fast`, so its first failing target hides the rest",
                targets.len()
            )]);
        }
    }
    let test_groups = reached_groups(package, &targets, &selection, &enabled)?;
    Ok(CargoTest {
        package: (*package_name).to_owned(),
        custom,
        targets,
        test_groups,
    })
}

/// The test groups of the integration targets a step executes that it runs,
/// as [`CargoTest::test_groups`] has them. A filter that names a module by
/// its path, `m::...`, is an error when the enabled features compile out a
/// target's gated module `m` and no other executed target builds one.
fn reached_groups(
    package: &InventoryPackage,
    targets: &BTreeSet<ExecutingTarget>,
    selection: &CommandSelection<'_>,
    enabled: &BTreeSet<String>,
) -> Result<BTreeSet<GroupKey>, Vec<String>> {
    let executed = package
        .targets
        .iter()
        .filter(|metadata| targets.iter().any(|target| target_matches(target, metadata)))
        .collect::<Vec<_>>();
    let built = |name: &str| {
        executed.iter().any(|target| {
            target
                .modules
                .get(name)
                .is_some_and(|gate| gate.as_ref().is_none_or(|gate| gate.matches(enabled)))
        })
    };
    let mut groups = BTreeSet::new();
    for target in &executed {
        for group in test_groups(target) {
            if group.runs(selection, enabled) {
                let (module, gate) = group.key();
                groups.insert((target.name.clone(), module, gate));
            }
        }
    }
    let mut errors = Vec::new();
    for target in &executed {
        for (name, module) in &target.module_feature_gates {
            if !module.predicate.matches(enabled) && !built(name) {
                let prefix = format!("{name}::");
                for filter in selection.filters.iter().filter(|filter| filter.starts_with(&prefix)) {
                    errors.push(format!(
                        "suite test:{} module `{name}` selected by filter `{filter}` is disabled by source feature cfg `{}`, enabled features are {enabled:?}",
                        target.name,
                        module.predicate.canonical()
                    ));
                }
            }
        }
    }
    if errors.is_empty() { Ok(groups) } else { Err(errors) }
}

/// The targets named selectors execute. Each named selector must match a
/// metadata target the enabled features build, so a missing target or
/// feature is reported as its cause.
fn named_targets(
    package: &InventoryPackage,
    enabled: &BTreeSet<String>,
    selection: &CargoCommandSelection<'_>,
) -> Result<BTreeSet<ExecutingTarget>, Vec<String>> {
    if selection.targets.iter().any(|selector| {
        package.targets.iter().any(|target| {
            target.feature_configuration_matches(enabled)
                && matches!(
                    resolved_target(selector, target),
                    ResolvedTargetSelection::Unsupported(_)
                )
        })
    }) {
        return Err(vec![
            "Cargo target selectors include an unsupported metadata target".to_owned(),
        ]);
    }
    let mut errors = Vec::new();
    for selector in &selection.targets {
        let Some(label) = selector_label(selector) else {
            continue;
        };
        let candidates = package
            .targets
            .iter()
            .filter(|target| matches!(resolved_target(selector, target), ResolvedTargetSelection::Selected(_)))
            .collect::<Vec<_>>();
        if candidates.is_empty() {
            errors.push(format!("Cargo metadata has no target matching {label}"));
            continue;
        }
        if candidates
            .iter()
            .any(|target| target.feature_configuration_matches(enabled))
        {
            continue;
        }
        for target in candidates {
            if !target.required_features.is_subset(enabled) {
                errors.push(format!(
                    "suite {label} requires features {:?}, enabled features are {enabled:?}",
                    target.required_features
                ));
            }
            if let Some(predicate) = target
                .source_feature_gate
                .as_ref()
                .filter(|predicate| !predicate.matches(enabled))
            {
                errors.push(format!(
                    "suite {label} is disabled by source feature cfg `{}`, enabled features are {enabled:?}",
                    predicate.canonical()
                ));
            }
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    let selected = explicitly_selected_targets(package, enabled, selection);
    if selected.is_empty() {
        return Err(vec![
            "Cargo target selectors match no reachable metadata target".to_owned(),
        ]);
    }
    Ok(selected.into_iter().collect())
}

fn selector_label(selector: &CargoTargetSelector<'_>) -> Option<String> {
    match selector {
        CargoTargetSelector::Lib => Some("lib".to_owned()),
        CargoTargetSelector::Doc => Some("doc".to_owned()),
        CargoTargetSelector::Bin(name) => Some(format!("bin:{name}")),
        CargoTargetSelector::IntegrationTest(name) => Some(format!("test:{name}")),
        CargoTargetSelector::Example(name) => Some(format!("example:{name}")),
        CargoTargetSelector::Bench(name) => Some(format!("bench:{name}")),
        CargoTargetSelector::Bins
        | CargoTargetSelector::Tests
        | CargoTargetSelector::Examples
        | CargoTargetSelector::Benches
        | CargoTargetSelector::AllTargets => None,
    }
}

/// Why a target a libtest step executes is not a libtest suite, when it is
/// not one.
fn not_libtest(package: &InventoryPackage, target: &ExecutingTarget) -> Option<String> {
    let label = executing_target_label(target);
    let custom_harness = || format!("Cargo target `{label}` uses a custom harness, not libtest");
    match target {
        ExecutingTarget::DocTests(_) => None,
        ExecutingTarget::Library
        | ExecutingTarget::Binary(_)
        | ExecutingTarget::IntegrationTest(_)
        | ExecutingTarget::Example(_)
        | ExecutingTarget::Bench(_) => package
            .targets
            .iter()
            .any(|metadata| target_matches(target, metadata) && !metadata.uses_libtest_harness)
            .then(custom_harness),
        ExecutingTarget::CustomHarness(_) => Some(custom_harness()),
        ExecutingTarget::Unsupported(_) => Some(format!("Cargo target `{label}` is not a libtest suite")),
    }
}

#[cfg(test)]
#[path = "../tests/step_catalog/cargo_test/mod.rs"]
mod tests;
