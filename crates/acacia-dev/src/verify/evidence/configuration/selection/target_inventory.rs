use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

use cargo_metadata::{MetadataCommand, Package, Target, TargetKind};

use super::{command_selection, CargoCommandSelection, CargoTargetSelector, CommandSelection};
use crate::verify::verify_steps::all_steps;
use crate::verify::{
    evidence::{CargoTestTarget, EvidencePolicy, LibtestTarget},
    process::{run_captured_command, VERIFIER_HELPER_TIMEOUT},
    step::Step,
};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum InventoryKind {
    Library,
    Binary,
    IntegrationTest,
    CustomHarness,
    Example,
    Bench,
    CustomBuild,
    Unsupported(String),
}

#[derive(Clone, Debug)]
struct InventoryTarget {
    name: String,
    kind: InventoryKind,
    required_features: BTreeSet<String>,
    tested_by_default: bool,
    doctest: bool,
}

#[derive(Clone, Debug)]
struct InventoryPackage {
    features: BTreeMap<String, Vec<String>>,
    targets: Vec<InventoryTarget>,
}

#[derive(Clone, Debug, Default)]
struct CargoInventory {
    packages: BTreeMap<String, InventoryPackage>,
}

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

impl CargoInventory {
    fn workspace(root: &Path) -> Result<Self, String> {
        let mut metadata_command = MetadataCommand::new();
        metadata_command.manifest_path(root.join("Cargo.toml"));
        metadata_command.no_deps();
        let mut command = metadata_command.cargo_command();
        let output = run_captured_command(&mut command, None, VERIFIER_HELPER_TIMEOUT)
            .map_err(|error| format!("read Cargo workspace metadata: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "read Cargo workspace metadata: cargo metadata failed with {}: {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        let stdout = std::str::from_utf8(&output.stdout)
            .map_err(|error| format!("read Cargo workspace metadata as UTF-8: {error}"))?;
        let json = stdout
            .lines()
            .find(|line| line.starts_with('{'))
            .ok_or_else(|| "read Cargo workspace metadata: output contained no JSON".to_string())?;
        let metadata = MetadataCommand::parse(json)
            .map_err(|error| format!("read Cargo workspace metadata: {error}"))?;
        let mut inventory = Self::default();
        for package in metadata
            .packages
            .iter()
            .filter(|package| metadata.workspace_members.contains(&package.id))
        {
            let custom_harnesses = custom_harnesses(package)?;
            let targets = package
                .targets
                .iter()
                .map(|target| inventory_target(target, &custom_harnesses))
                .collect::<Vec<_>>();
            for custom in &custom_harnesses {
                if !targets.iter().any(|target| {
                    target.name == *custom && target.kind == InventoryKind::CustomHarness
                }) {
                    return Err(format!(
                        "{} declares custom test harness `{custom}` but Cargo metadata omits it",
                        package.name
                    ));
                }
            }
            if inventory
                .packages
                .insert(
                    package.name.to_string(),
                    InventoryPackage {
                        features: package.features.clone(),
                        targets,
                    },
                )
                .is_some()
            {
                return Err(format!(
                    "Cargo metadata contains duplicate workspace package `{}`",
                    package.name
                ));
            }
        }
        Ok(inventory)
    }
}

pub(crate) fn validate_cargo_test_catalog(root: &Path, steps: &[Step]) -> Result<(), String> {
    let inventory = CargoInventory::workspace(root)?;
    let mut errors = validate_catalog(&inventory, steps);
    if errors.is_empty() {
        let complete_catalog = all_steps();
        errors.extend(validate_catalog(&inventory, &complete_catalog));
        if errors.is_empty() {
            errors.extend(omissions::validate_deferred_target_ledger(
                &inventory,
                &complete_catalog,
            ));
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

fn custom_harnesses(package: &Package) -> Result<BTreeSet<String>, String> {
    let text = std::fs::read_to_string(package.manifest_path.as_std_path())
        .map_err(|error| format!("read {}: {error}", package.manifest_path))?;
    let manifest = text
        .parse::<toml::Value>()
        .map_err(|error| format!("parse {}: {error}", package.manifest_path))?;
    Ok(manifest
        .get("test")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_table)
        .filter(|test| {
            test.get("harness")
                .and_then(toml::Value::as_bool)
                .is_some_and(|harness| !harness)
        })
        .filter_map(|test| test.get("name").and_then(toml::Value::as_str))
        .map(str::to_string)
        .collect())
}

fn inventory_target(target: &Target, custom_harnesses: &BTreeSet<String>) -> InventoryTarget {
    let kind = if target.is_test() {
        if custom_harnesses.contains(&target.name) {
            InventoryKind::CustomHarness
        } else {
            InventoryKind::IntegrationTest
        }
    } else if target.is_bin() {
        InventoryKind::Binary
    } else if target.is_example() {
        InventoryKind::Example
    } else if target.is_bench() {
        InventoryKind::Bench
    } else if target.is_custom_build() {
        InventoryKind::CustomBuild
    } else if target.kind.iter().any(|kind| {
        matches!(
            kind,
            TargetKind::Lib
                | TargetKind::RLib
                | TargetKind::DyLib
                | TargetKind::CDyLib
                | TargetKind::StaticLib
                | TargetKind::ProcMacro
        )
    }) {
        InventoryKind::Library
    } else {
        InventoryKind::Unsupported(
            target
                .kind
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(","),
        )
    };
    InventoryTarget {
        name: target.name.clone(),
        kind,
        required_features: target.required_features.iter().cloned().collect(),
        tested_by_default: target.test,
        doctest: target.doctest,
    }
}

fn validate_catalog(inventory: &CargoInventory, steps: &[Step]) -> Vec<String> {
    let mut errors = Vec::new();
    for step in steps {
        if step.program != "cargo" || step.args.first().copied() != Some("test") {
            continue;
        }
        let selection = match command_selection(&step.args) {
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
        EvidencePolicy::CustomHarness(_) => true,
        EvidencePolicy::RequiredCapability(required) => is_custom_harness(&required.oracle),
        _ => false,
    }
}

fn enabled_features(
    package_name: &str,
    package: &InventoryPackage,
    selection: &CargoCommandSelection<'_>,
) -> Result<BTreeSet<String>, String> {
    if selection.no_default_features && selection.all_features {
        return Err("Cargo test combines `--no-default-features` and `--all-features`".to_string());
    }
    let mut enabled = BTreeSet::new();
    if selection.all_features {
        enabled.extend(package.features.keys().cloned());
    } else {
        if !selection.no_default_features && package.features.contains_key("default") {
            enabled.insert("default".to_string());
        }
        for raw in &selection.features {
            for requested in
                raw.split(|character: char| character == ',' || character.is_whitespace())
            {
                if requested.is_empty() {
                    continue;
                }
                let feature = requested
                    .strip_prefix(&format!("{package_name}/"))
                    .unwrap_or(requested);
                if !feature.contains('/') && !package.features.contains_key(feature) {
                    return Err(format!(
                        "Cargo test requests unknown feature `{requested}` for `{package_name}`"
                    ));
                }
                if !feature.contains('/') {
                    enabled.insert(feature.to_string());
                }
            }
        }
    }
    let mut pending = enabled.iter().cloned().collect::<Vec<_>>();
    while let Some(feature) = pending.pop() {
        for dependency in package.features.get(&feature).into_iter().flatten() {
            if dependency.starts_with("dep:") || dependency.contains('/') {
                continue;
            }
            if package.features.contains_key(dependency) && enabled.insert(dependency.clone()) {
                pending.push(dependency.clone());
            }
        }
    }
    Ok(enabled)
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
            }
            Err(error) => errors.push(format!("{}: {error}", step.id.as_str())),
        }
    }
    if target.selection.package_wide {
        let selected = default_executing_targets(package, enabled, selection.filter.is_none());
        let claimed = target
            .required_suites
            .iter()
            .filter_map(|suite| suite_identity(suite.target))
            .collect::<BTreeSet<_>>();
        let missing = selected.difference(&claimed).cloned().collect::<Vec<_>>();
        let extra = claimed.difference(&selected).cloned().collect::<Vec<_>>();
        if !missing.is_empty() || !extra.is_empty() {
            errors.push(format!(
                "{}: package-wide Cargo selection has uncovered targets {missing:?} and non-selected claims {extra:?}",
                step.id.as_str()
            ));
        }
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
    if target.kind == InventoryKind::CustomHarness {
        return Err(format!(
            "Cargo target `test:{}` is a custom harness, not libtest",
            target.name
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
        if !target.tested_by_default || !target.required_features.is_subset(enabled) {
            continue;
        }
        match &target.kind {
            InventoryKind::Library => {
                selected.insert(ExecutingTarget::Library);
                if include_doctests && target.doctest {
                    selected.insert(ExecutingTarget::DocTests(target.name.clone()));
                }
            }
            InventoryKind::Binary => {
                selected.insert(ExecutingTarget::Binary(target.name.clone()));
            }
            InventoryKind::IntegrationTest => {
                selected.insert(ExecutingTarget::IntegrationTest(target.name.clone()));
            }
            InventoryKind::CustomHarness => {
                selected.insert(ExecutingTarget::CustomHarness(target.name.clone()));
            }
            InventoryKind::Unsupported(kind) => {
                selected.insert(ExecutingTarget::Unsupported(format!(
                    "{}:{kind}",
                    target.name
                )));
            }
            InventoryKind::Example | InventoryKind::Bench | InventoryKind::CustomBuild => {}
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
            "{}: custom-harness evidence must select exactly one Cargo custom harness, selected {selected:?}",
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
            if !target.required_features.is_subset(enabled) {
                continue;
            }
            match (selector, &target.kind) {
                (CargoTargetSelector::Lib, InventoryKind::Library) => {
                    selected.insert(ExecutingTarget::Library);
                }
                (CargoTargetSelector::Doc, InventoryKind::Library) if target.doctest => {
                    selected.insert(ExecutingTarget::DocTests(target.name.clone()));
                }
                (CargoTargetSelector::Bin(name), InventoryKind::Binary) if target.name == *name => {
                    selected.insert(ExecutingTarget::Binary(target.name.clone()));
                }
                (CargoTargetSelector::Bins, InventoryKind::Binary) => {
                    selected.insert(ExecutingTarget::Binary(target.name.clone()));
                }
                (CargoTargetSelector::IntegrationTest(name), InventoryKind::IntegrationTest)
                    if target.name == *name =>
                {
                    selected.insert(ExecutingTarget::IntegrationTest(target.name.clone()));
                }
                (CargoTargetSelector::IntegrationTest(name), InventoryKind::CustomHarness)
                    if target.name == *name =>
                {
                    selected.insert(ExecutingTarget::CustomHarness(target.name.clone()));
                }
                (CargoTargetSelector::Tests, InventoryKind::IntegrationTest) => {
                    selected.insert(ExecutingTarget::IntegrationTest(target.name.clone()));
                }
                (CargoTargetSelector::Tests, InventoryKind::CustomHarness) => {
                    selected.insert(ExecutingTarget::CustomHarness(target.name.clone()));
                }
                (CargoTargetSelector::Example(name), InventoryKind::Example)
                    if target.name == *name =>
                {
                    selected.insert(ExecutingTarget::Example(target.name.clone()));
                }
                (CargoTargetSelector::Examples, InventoryKind::Example) => {
                    selected.insert(ExecutingTarget::Example(target.name.clone()));
                }
                (CargoTargetSelector::Bench(name), InventoryKind::Bench)
                    if target.name == *name =>
                {
                    selected.insert(ExecutingTarget::Bench(target.name.clone()));
                }
                (CargoTargetSelector::Benches, InventoryKind::Bench) => {
                    selected.insert(ExecutingTarget::Bench(target.name.clone()));
                }
                (CargoTargetSelector::AllTargets, _) => {
                    selected.extend(target_identity(target));
                }
                _ => {}
            }
        }
    }
    selected.into_iter().collect()
}

fn target_identity(target: &InventoryTarget) -> Option<ExecutingTarget> {
    match &target.kind {
        InventoryKind::Library => Some(ExecutingTarget::Library),
        InventoryKind::Binary => Some(ExecutingTarget::Binary(target.name.clone())),
        InventoryKind::IntegrationTest => {
            Some(ExecutingTarget::IntegrationTest(target.name.clone()))
        }
        InventoryKind::CustomHarness => Some(ExecutingTarget::CustomHarness(target.name.clone())),
        InventoryKind::Example => Some(ExecutingTarget::Example(target.name.clone())),
        InventoryKind::Bench => Some(ExecutingTarget::Bench(target.name.clone())),
        InventoryKind::CustomBuild => None,
        InventoryKind::Unsupported(kind) => Some(ExecutingTarget::Unsupported(format!(
            "{}:{kind}",
            target.name
        ))),
    }
}

#[path = "target_inventory/omissions.rs"]
mod omissions;

#[cfg(test)]
#[path = "target_inventory/tests.rs"]
mod tests;
