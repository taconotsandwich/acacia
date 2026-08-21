use std::collections::BTreeSet;

use acacia_validation::{
    CatalogProjection, CompletenessInventory, EvidenceDigest, WorkspaceSubject,
};

use crate::verify::{all_steps, CargoInventory, InventoryKind, InventoryTarget, Step};

use super::{
    bindings::{action_binding_records, step_binding_records},
    catalog::live_catalog_at_root,
    projection::build_projection,
};

#[path = "inventory/coverage.rs"]
mod coverage;
#[path = "inventory/evidence.rs"]
mod evidence;
#[path = "inventory/exclusions.rs"]
mod exclusions;
#[path = "inventory/reachability.rs"]
mod reachability;

#[cfg(test)]
pub(crate) use reachability::exact_cargo_package;

#[cfg(test)]
pub(crate) fn live_completeness_inventory() -> Result<CompletenessInventory, String> {
    let root = crate::workspace_root()?;
    live_completeness_inventory_at_root(&root)
}

pub(super) fn live_completeness_inventory_at_root(
    root: &std::path::Path,
) -> Result<CompletenessInventory, String> {
    let inventory = CargoInventory::workspace(root)?;
    let catalog = live_catalog_at_root(root)?;
    let catalog_digest = catalog
        .digest()
        .map_err(|error| format!("digest live formal catalog: {error}"))?;
    let steps = all_steps();
    let projection = build_projection(
        &catalog,
        &steps,
        step_binding_records()?,
        action_binding_records()?,
    )?;
    build_inventory(&inventory, &projection, &catalog_digest, &steps)
}

fn build_inventory(
    targets: &CargoInventory,
    projection: &CatalogProjection,
    catalog_digest: &EvidenceDigest,
    steps: &[Step],
) -> Result<CompletenessInventory, String> {
    for step in steps {
        if let Some(reason) = step.configuration_error() {
            return Err(format!(
                "completeness inventory step `{}` has invalid configuration: {reason}",
                step.id.as_str()
            ));
        }
    }
    targets.validate_test_catalog(steps)?;
    let subjects = workspace_subjects(targets)?;

    let inventory = CompletenessInventory::new(
        catalog_digest.clone(),
        subjects,
        coverage::coverage_mappings(projection, steps, targets)?,
        reachability::feature_configurations(steps, targets)?,
        evidence::bound_evidence_registrations(projection)?,
        exclusions::completeness_exclusions(targets)?,
    );
    inventory
        .validate()
        .map_err(|error| format!("live completeness inventory is invalid: {error}"))?;
    Ok(inventory)
}

fn workspace_subjects(targets: &CargoInventory) -> Result<Vec<WorkspaceSubject>, String> {
    let mut subjects = BTreeSet::new();
    for (package, inventory) in &targets.packages {
        subjects.insert(
            WorkspaceSubject::crate_package(package.clone()).map_err(|error| error.to_string())?,
        );
        for target in &inventory.targets {
            subjects.insert(target_subject(package, target)?);
            if target.kind == InventoryKind::Library && target.doctest {
                subjects.insert(doctest_subject(package, target)?);
            }
        }
    }
    Ok(subjects.into_iter().collect())
}

pub(super) fn target_subject(
    package: &str,
    target: &InventoryTarget,
) -> Result<WorkspaceSubject, String> {
    WorkspaceSubject::target(
        package,
        target.name.clone(),
        target.target_kind.clone(),
        target_class(&target.kind),
    )
    .map_err(|error| error.to_string())
}

pub(super) fn doctest_subject(
    package: &str,
    target: &InventoryTarget,
) -> Result<WorkspaceSubject, String> {
    if target.kind != InventoryKind::Library || !target.doctest {
        return Err(format!(
            "formal doctest subject requires a doctest-enabled library target, found `{package}/{}`",
            target.name
        ));
    }
    WorkspaceSubject::target(package, target.name.clone(), "doc", "doctest")
        .map_err(|error| error.to_string())
}

pub(super) const fn target_class(kind: &InventoryKind) -> &str {
    match kind {
        InventoryKind::Library => "library",
        InventoryKind::Binary => "binary",
        InventoryKind::IntegrationTest => "integration-test",
        InventoryKind::CustomHarness => "custom-harness",
        InventoryKind::Example => "example",
        InventoryKind::Bench => "benchmark",
        InventoryKind::CustomBuild => "custom-build",
        InventoryKind::Unsupported(_) => "unsupported",
    }
}

#[cfg(test)]
#[path = "../tests/formal/inventory/mod.rs"]
mod tests;
