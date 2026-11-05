use std::collections::BTreeSet;

use acacia_validation::{
    acceptance_summary::AcceptanceSummary, CatalogProjection, CompletenessInventory,
    EvidenceDigest, WorkspaceSubject,
};

use acacia_dev_catalog::cargo_inventory::{CargoInventory, InventoryKind, InventoryTarget};
use acacia_dev_catalog::step_catalog::{
    cargo_tests, catalog_steps, validate_cargo_test_targets, CatalogStep,
};

use super::{
    bindings::{action_binding_records, catalog_evidence_records},
    catalog::live_catalog_with_summary,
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
pub(crate) fn live_completeness_inventory() -> Result<CompletenessInventory, String> {
    let root = acacia_dev_support::workspace_root()?;
    live_completeness_inventory_at_root(&root, &super::catalog::test_acceptance_summary())
}

pub(super) fn live_completeness_inventory_at_root(
    root: &std::path::Path,
    acceptance: &AcceptanceSummary,
) -> Result<CompletenessInventory, String> {
    let inventory = CargoInventory::workspace(root)?;
    let steps = catalog_steps(root)?;
    let catalog = live_catalog_with_summary(catalog_evidence_records(&steps)?, acceptance)?;
    let catalog_digest = catalog
        .digest()
        .map_err(|error| format!("digest live formal catalog: {error}"))?;
    let projection = build_projection(&catalog, &steps, action_binding_records()?)?;
    build_inventory(&inventory, &projection, &catalog_digest, &steps)
}

fn build_inventory(
    targets: &CargoInventory,
    projection: &CatalogProjection,
    catalog_digest: &EvidenceDigest,
    steps: &[CatalogStep],
) -> Result<CompletenessInventory, String> {
    validate_cargo_test_targets(targets, steps)?;
    let tests = cargo_tests(targets, steps).map_err(|errors| errors.join("\n"))?;
    let subjects = workspace_subjects(targets)?;

    let inventory = CompletenessInventory::new(
        catalog_digest.clone(),
        subjects,
        coverage::coverage_mappings(projection, &tests, targets)?,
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
