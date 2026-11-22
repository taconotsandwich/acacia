use std::collections::{BTreeMap, BTreeSet};

use acacia_validation::{
    CatalogProjection, CoverageMapping, EvidenceDefinitionId, WorkspaceSubject,
};

use acacia_dev_catalog::cargo_inventory::CargoInventory;
use acacia_dev_catalog::cargo_selection::ExecutingTarget;
use acacia_dev_catalog::step_catalog::{CargoTest, target_matches};

use super::{doctest_subject, target_subject};

/// The workspace subjects each test-bearing cargo test step's evidence
/// covers: its package, executed targets and reviewed shared correctness sources.
pub(super) fn coverage_mappings(
    projection: &CatalogProjection,
    tests: &BTreeMap<&str, CargoTest>,
    targets: &CargoInventory,
) -> Result<Vec<CoverageMapping>, String> {
    let mut mappings = BTreeMap::<WorkspaceSubject, BTreeSet<EvidenceDefinitionId>>::new();
    for (step_id, test) in tests {
        let Some(projected) = projection.verifier_step(step_id) else {
            continue;
        };
        for subject in test_subjects(step_id, test, targets)? {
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

fn test_subjects(
    step_id: &str,
    test: &CargoTest,
    targets: &CargoInventory,
) -> Result<BTreeSet<WorkspaceSubject>, String> {
    let package = targets.packages.get(&test.package).ok_or_else(|| {
        format!(
            "formal coverage references unknown Cargo package `{}`",
            test.package
        )
    })?;
    let mut subjects =
        BTreeSet::from([WorkspaceSubject::crate_package(test.package.clone())
            .map_err(|error| error.to_string())?]);
    for target in &test.targets {
        let matches = package
            .targets
            .iter()
            .filter(|metadata| target_matches(target, metadata))
            .collect::<Vec<_>>();
        let [metadata] = matches.as_slice() else {
            return Err(format!(
                "formal coverage for `{step_id}` resolves `{}` target {target:?} to {} Cargo targets, expected exactly one",
                test.package,
                matches.len()
            ));
        };
        subjects.insert(if matches!(target, ExecutingTarget::DocTests(_)) {
            doctest_subject(&test.package, metadata)?
        } else {
            target_subject(&test.package, metadata)?
        });
    }
    // video_project includes the example source and invokes its untimed
    // preparation, execution and artifact correctness assertions.
    if step_id == "video.packaged-contract" {
        if test.package != "acacia-test-runner"
            || test.custom
            || !test.test_groups.contains(&(
                "integration".to_owned(),
                Some("video_project".to_owned()),
                None,
            ))
        {
            return Err("formal coverage for `video.packaged-contract` requires the shared video_project integration module".to_owned());
        }
        let example = package
            .targets
            .iter()
            .find(|target| {
                target.name == "video-packaged"
                    && target.kind == acacia_dev_catalog::cargo_inventory::InventoryKind::Example
            })
            .ok_or("formal shared video coverage requires example `video-packaged`")?;
        subjects.insert(target_subject(&test.package, example)?);
    }
    Ok(subjects)
}

#[cfg(test)]
#[path = "../../tests/formal/inventory/coverage/mod.rs"]
mod tests;
