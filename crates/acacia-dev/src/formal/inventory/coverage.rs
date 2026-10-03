use std::collections::{BTreeMap, BTreeSet};

use acacia_validation::{
    CatalogProjection, CoverageMapping, EvidenceDefinitionId, WorkspaceSubject,
};

use crate::cargo_inventory::{CargoInventory, InventoryKind, InventoryTarget};
use crate::cargo_selection::{custom_harness_command_selection, CargoTargetSelector};
use crate::cargo_target::CargoTestTarget;
use crate::verify::{EvidencePolicy, LibtestSuite, LibtestTarget, Step};

use super::{
    doctest_subject,
    reachability::{cargo_args, exact_cargo_package},
    target_subject,
};

pub(super) fn coverage_mappings(
    projection: &CatalogProjection,
    steps: &[Step],
    targets: &CargoInventory,
) -> Result<Vec<CoverageMapping>, String> {
    let mut mappings = BTreeMap::<WorkspaceSubject, BTreeSet<EvidenceDefinitionId>>::new();
    for step in steps {
        let Some(projected) = projection.verifier_step(step.id.as_str()) else {
            continue;
        };
        let mut subjects = BTreeSet::new();
        collect_policy_subjects(&step.evidence_policy, step, targets, &mut subjects)?;
        for subject in subjects {
            mappings
                .entry(subject)
                .or_default()
                .extend(projected.evidence_ids.iter().cloned());
        }
    }
    Ok(mappings
        .into_iter()
        .map(|(subject, evidence)| CoverageMapping::new(subject, evidence.into_iter().collect()))
        .collect())
}

fn collect_policy_subjects(
    policy: &EvidencePolicy,
    step: &Step,
    targets: &CargoInventory,
    subjects: &mut BTreeSet<WorkspaceSubject>,
) -> Result<(), String> {
    match policy {
        EvidencePolicy::LibtestTarget(target) => {
            collect_libtest_subjects(target, step, targets, subjects)?;
        }
        EvidencePolicy::AcceptanceArtifact(_) => {
            collect_custom_harness_subjects(step, targets, subjects)?;
        }
        EvidencePolicy::RequiredCapability(required) => {
            collect_policy_subjects(&required.oracle, step, targets, subjects)?;
        }
        EvidencePolicy::KaniProof
        | EvidencePolicy::MaintenanceCommand
        | EvidencePolicy::CompileOnly
        | EvidencePolicy::DotnetTestTarget(_)
        | EvidencePolicy::AcceptanceCatalog(_)
        | EvidencePolicy::ArtifactInspection(_) => {}
    }
    Ok(())
}

fn collect_libtest_subjects(
    target: &LibtestTarget,
    step: &Step,
    targets: &CargoInventory,
    subjects: &mut BTreeSet<WorkspaceSubject>,
) -> Result<(), String> {
    let package = exact_required_package(step)?;
    if target.packages.as_slice() != [package.as_str()] {
        return Err(format!(
            "formal coverage for `{}` requires one exact policy package matching `{package}`, found {:?}",
            step.id.as_str(),
            target.packages
        ));
    }
    subjects.insert(
        WorkspaceSubject::crate_package(package.clone()).map_err(|error| error.to_string())?,
    );
    for suite in &target.required_suites {
        if suite.package != package {
            return Err(format!(
                "formal coverage for `{}` has suite package `{}` outside exact package `{package}`",
                step.id.as_str(),
                suite.package
            ));
        }
        let inventory_target = exact_suite_target(suite, targets)?;
        let subject = if matches!(suite.target, CargoTestTarget::DocTests(_)) {
            doctest_subject(suite.package, inventory_target)?
        } else {
            target_subject(suite.package, inventory_target)?
        };
        subjects.insert(subject);
    }
    Ok(())
}

fn exact_suite_target<'a>(
    suite: &LibtestSuite,
    targets: &'a CargoInventory,
) -> Result<&'a InventoryTarget, String> {
    let (kind, name, requires_doctests) = match suite.target {
        CargoTestTarget::Lib => (InventoryKind::Library, None, false),
        CargoTestTarget::Bin(name) => (InventoryKind::Binary, Some(name), false),
        CargoTestTarget::IntegrationTest(name) => {
            (InventoryKind::IntegrationTest, Some(name), false)
        }
        CargoTestTarget::DocTests(name) => (InventoryKind::Library, Some(name), true),
        CargoTestTarget::Default => {
            return Err(format!(
                "formal coverage requires target-exact suites; `{}` uses a default aggregate",
                suite.package
            ))
        }
    };
    let package = targets.packages.get(suite.package).ok_or_else(|| {
        format!(
            "formal coverage references unknown Cargo package `{}`",
            suite.package
        )
    })?;
    let matches = package
        .targets
        .iter()
        .filter(|target| target.kind == kind && name.is_none_or(|name| target.name == name))
        .collect::<Vec<_>>();
    let [target] = matches.as_slice() else {
        return Err(format!(
            "formal coverage resolves `{}` suite {:?} to {} Cargo targets, expected exactly one",
            suite.package,
            suite.target,
            matches.len()
        ));
    };
    if requires_doctests && !target.doctest {
        return Err(format!(
            "formal coverage resolves `{}` doctest suite to target `{}` with doctests disabled",
            suite.package, target.name
        ));
    }
    Ok(target)
}

fn collect_custom_harness_subjects(
    step: &Step,
    targets: &CargoInventory,
    subjects: &mut BTreeSet<WorkspaceSubject>,
) -> Result<(), String> {
    let package = exact_required_package(step)?;
    let cargo_args = cargo_args(&step.args);
    let selection = custom_harness_command_selection(cargo_args)?;
    let [CargoTargetSelector::IntegrationTest(name)] = selection.cargo.targets.as_slice() else {
        return Err(format!(
            "formal custom-harness coverage for `{}` requires one exact `--test` selector",
            step.id.as_str()
        ));
    };
    let inventory_package = targets.packages.get(&package).ok_or_else(|| {
        format!("formal custom-harness coverage references unknown package `{package}`")
    })?;
    let matches = inventory_package
        .targets
        .iter()
        .filter(|target| target.kind == InventoryKind::CustomHarness && target.name == *name)
        .collect::<Vec<_>>();
    let [target] = matches.as_slice() else {
        return Err(format!(
            "formal custom-harness coverage for `{}` resolves `{package}/{}` to {} targets, expected exactly one",
            step.id.as_str(),
            name,
            matches.len()
        ));
    };
    subjects.insert(target_subject(&package, target)?);
    subjects.insert(WorkspaceSubject::crate_package(package).map_err(|error| error.to_string())?);
    Ok(())
}

fn exact_required_package(step: &Step) -> Result<String, String> {
    exact_cargo_package(&step.args)?.ok_or_else(|| {
        format!(
            "formal coverage for `{}` requires one exact Cargo package",
            step.id.as_str()
        )
    })
}

#[cfg(test)]
#[path = "../../tests/formal/inventory/coverage/mod.rs"]
mod tests;
