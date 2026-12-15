use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use acacia_asset::{AssetKey, ImportManifest, ImportTarget};
use acacia_core::{AssetId, DependencyGraph, DependencyGraphError};
use acacia_import_protocol::ImportFailure;

use super::{Candidate, ImportBatchPlan, current_source_key, planning_failure, project_source_key};

pub(super) fn build_batch_plan(
    mut candidates: Vec<Candidate>,
    claimed_candidates: &BTreeMap<AssetKey, AssetId>,
    claimed_owner_by_source: &BTreeMap<AssetKey, AssetKey>,
    registry: &acacia_asset::AssetRegistry,
    manifest: &ImportManifest,
    project_root: &Path,
    target: &ImportTarget,
) -> Result<ImportBatchPlan, ImportFailure> {
    let index_by_source = candidates
        .iter()
        .enumerate()
        .map(|(index, candidate)| (candidate.planned.source_key().clone(), index))
        .collect::<BTreeMap<_, _>>();
    let index_by_primary = candidates
        .iter()
        .enumerate()
        .map(|(index, candidate)| (candidate.planned.asset_id, index))
        .collect::<HashMap<_, _>>();
    let claimed_source_by_id = claimed_candidates
        .iter()
        .map(|(source, asset_id)| (*asset_id, source.clone()))
        .collect::<HashMap<_, _>>();
    let mut registered_asset_ids = candidates
        .iter()
        .map(|candidate| vec![candidate.planned.asset_id])
        .collect::<Vec<_>>();
    let mut claimed_source_keys = Vec::with_capacity(candidates.len());
    for candidate in &candidates {
        claimed_source_keys.push(
            candidate
                .planned
                .planning_action
                .source_inputs()
                .iter()
                .filter(|input| input.is_claimed())
                .map(|input| input.source_key().clone())
                .collect::<Vec<_>>(),
        );
    }
    for (claimed_source, asset_id) in claimed_candidates {
        let owner_source = claimed_owner_by_source
            .get(claimed_source)
            .expect("a suppressed import candidate has one retained claim owner");
        let owner = *index_by_source
            .get(owner_source)
            .expect("a retained claim owner is present in the import batch");
        registered_asset_ids[owner].push(*asset_id);
    }
    for ids in &mut registered_asset_ids {
        ids.sort_by_key(AssetId::value);
        ids.dedup();
    }
    let primary_ids = candidates
        .iter()
        .map(|candidate| candidate.planned.asset_id)
        .collect::<Vec<_>>();
    let mut edges = BTreeSet::new();

    for (consumer, candidate) in candidates.iter_mut().enumerate() {
        let dependencies = candidate.planned.planning_action.asset_dependencies().to_vec();
        for dependency in dependencies {
            let Some(owner) = resolve_dependency_owner(
                dependency.asset_id(),
                dependency.references(),
                &index_by_source,
                &index_by_primary,
                claimed_candidates,
                &claimed_source_by_id,
                claimed_owner_by_source,
                registry,
                manifest,
                project_root,
                target,
            )?
            else {
                continue;
            };
            let (producer, expected_output) = match owner {
                DependencyOwner::Direct(producer) => (producer, dependency.asset_id()),
                DependencyOwner::ClaimOwner(producer) => (producer, primary_ids[producer]),
            };
            if producer == consumer {
                return Err(planning_failure(
                    project_root,
                    target,
                    format!(
                        "import source `{}` depends on its own output {}",
                        candidate.planned.source_key(),
                        dependency.asset_id()
                    ),
                ));
            }
            edges.insert((producer, consumer));
            candidate.planned.internal_dependencies.push(expected_output);
        }
        candidate.planned.internal_dependencies.sort_by_key(AssetId::value);
        candidate.planned.internal_dependencies.dedup();
    }

    let graph = DependencyGraph::new(candidates.len(), edges).map_err(|error| {
        planning_failure(
            project_root,
            target,
            format!("import batch dependency graph is invalid: {error}"),
        )
    })?;
    if let Err(DependencyGraphError::Cycle { unresolved_nodes }) = graph.topological_order() {
        let sources = unresolved_nodes
            .into_iter()
            .map(|index| candidates[index].planned.source_key().to_string())
            .collect::<Vec<_>>();
        return Err(planning_failure(
            project_root,
            target,
            format!(
                "import batch cannot order cyclic dependencies blocking [{}]",
                sources.join(", ")
            ),
        ));
    }

    Ok(ImportBatchPlan {
        actions: candidates
            .into_iter()
            .map(|candidate| Some(candidate.planned))
            .collect(),
        graph,
        registered_asset_ids,
        claimed_source_keys,
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum DependencyOwner {
    Direct(usize),
    ClaimOwner(usize),
}

#[derive(Default)]
struct ResolvedOwners {
    direct: BTreeSet<usize>,
    claimed: BTreeSet<usize>,
}

#[allow(clippy::too_many_arguments)]
fn resolve_dependency_owner(
    dependency: AssetId,
    references: &[String],
    index_by_source: &BTreeMap<AssetKey, usize>,
    index_by_primary: &HashMap<AssetId, usize>,
    claimed_candidates: &BTreeMap<AssetKey, AssetId>,
    claimed_source_by_id: &HashMap<AssetId, AssetKey>,
    claimed_owner_by_source: &BTreeMap<AssetKey, AssetKey>,
    registry: &acacia_asset::AssetRegistry,
    manifest: &ImportManifest,
    project_root: &Path,
    target: &ImportTarget,
) -> Result<Option<DependencyOwner>, ImportFailure> {
    let mut owners = ResolvedOwners::default();
    let mut missing_imported_source = None;

    if let Some(index) = index_by_primary.get(&dependency) {
        owners.direct.insert(*index);
    }
    if let Some(claimed_source) = claimed_source_by_id.get(&dependency) {
        collect_source_owner(
            claimed_source,
            index_by_source,
            claimed_candidates,
            claimed_owner_by_source,
            &mut owners,
            &mut missing_imported_source,
        );
    }
    for reference in references {
        if let Some(source) = project_source_key(reference) {
            collect_source_owner(
                &source,
                index_by_source,
                claimed_candidates,
                claimed_owner_by_source,
                &mut owners,
                &mut missing_imported_source,
            );
            if registry
                .lookup_by_key(&source)
                .is_some_and(|entry| entry.importer().is_some())
                && !index_by_source.contains_key(&source)
            {
                missing_imported_source.get_or_insert(source);
            }
        }
    }
    if let Some(entry) = registry.lookup(dependency)
        && let Some(source) = project_source_key(entry.key().as_str())
    {
        collect_source_owner(
            &source,
            index_by_source,
            claimed_candidates,
            claimed_owner_by_source,
            &mut owners,
            &mut missing_imported_source,
        );
        let source_entry = registry.lookup_by_key(&source).unwrap_or(entry);
        if source_entry.importer().is_some() && !index_by_source.contains_key(&source) {
            missing_imported_source.get_or_insert(source);
        }
    }
    if let Some(record) = manifest.record_for_output(dependency) {
        let source = current_source_key(record, registry);
        collect_source_owner(
            &source,
            index_by_source,
            claimed_candidates,
            claimed_owner_by_source,
            &mut owners,
            &mut missing_imported_source,
        );
        if !index_by_source.contains_key(&source) {
            missing_imported_source.get_or_insert(source);
        }
    }

    let all_owners = owners.direct.union(&owners.claimed).copied().collect::<BTreeSet<_>>();
    if all_owners.len() > 1 {
        let sources = all_owners
            .iter()
            .map(|index| {
                index_by_source
                    .iter()
                    .find(|(_, candidate)| *candidate == index)
                    .unwrap()
                    .0
            })
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        return Err(planning_failure(
            project_root,
            target,
            format!(
                "asset dependency {dependency} resolves to conflicting import sources [{}]",
                sources.join(", ")
            ),
        ));
    }
    if let Some(owner) = owners.direct.into_iter().next() {
        return Ok(Some(DependencyOwner::Direct(owner)));
    }
    if let Some(owner) = owners.claimed.into_iter().next() {
        return Ok(Some(DependencyOwner::ClaimOwner(owner)));
    }
    if let Some(source) = missing_imported_source {
        return Err(planning_failure(
            project_root,
            target,
            format!("asset dependency {dependency} requires importer-managed source `{source}` outside the batch"),
        ));
    }
    Ok(None)
}

fn collect_source_owner(
    source: &AssetKey,
    index_by_source: &BTreeMap<AssetKey, usize>,
    claimed_candidates: &BTreeMap<AssetKey, AssetId>,
    claimed_owner_by_source: &BTreeMap<AssetKey, AssetKey>,
    owners: &mut ResolvedOwners,
    missing_imported_source: &mut Option<AssetKey>,
) {
    if let Some(index) = index_by_source.get(source) {
        owners.direct.insert(*index);
    } else if let Some(owner_source) = claimed_owner_by_source.get(source) {
        owners.claimed.insert(
            *index_by_source
                .get(owner_source)
                .expect("a retained claimed-source owner is present in the batch"),
        );
    } else if claimed_candidates.contains_key(source) {
        missing_imported_source.get_or_insert_with(|| source.clone());
    }
}

#[cfg(test)]
#[path = "../../tests/pipeline/planning/batch_graph/mod.rs"]
mod tests;
