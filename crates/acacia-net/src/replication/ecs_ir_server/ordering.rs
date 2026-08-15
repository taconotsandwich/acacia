use std::collections::{BTreeMap, BTreeSet};

use acacia_core::{DependencyGraph, DependencyGraphError};

use super::super::ecs_ir_wire::EcsIrScriptKey;
use super::baseline::PeerBaseline;
use super::current::RuntimeScriptStorage;
use super::errors::EcsIrServerError;
use super::membership::ServerMembershipCache;

#[derive(Clone, Copy)]
pub(super) enum ScriptDependencyDirection {
    PrerequisitesFirst,
    DependentsFirst,
}

pub(super) fn validate_current_script_dependencies(
    scripts: &BTreeMap<EcsIrScriptKey, RuntimeScriptStorage>,
    dependencies: &BTreeMap<u64, Vec<u64>>,
) -> Result<(), EcsIrServerError> {
    for key in scripts.keys() {
        for required_type_id in dependencies
            .get(&key.script_type_id())
            .into_iter()
            .flatten()
        {
            let required = EcsIrScriptKey::new(key.entity(), *required_type_id)?;
            if !scripts.contains_key(&required) {
                return Err(EcsIrServerError::MissingRequiredScript {
                    entity: key.entity(),
                    script_type_id: key.script_type_id(),
                    required_type_id: *required_type_id,
                });
            }
        }
    }
    Ok(())
}

pub(super) fn order_script_keys(
    keys: BTreeSet<EcsIrScriptKey>,
    dependencies: &BTreeMap<u64, Vec<u64>>,
    direction: ScriptDependencyDirection,
) -> Result<Vec<EcsIrScriptKey>, EcsIrServerError> {
    let keys_by_index = keys.iter().copied().collect::<Vec<_>>();
    let indices = keys_by_index
        .iter()
        .copied()
        .enumerate()
        .map(|(index, key)| (key, index))
        .collect::<BTreeMap<_, _>>();
    let mut edges = Vec::new();
    for key in &keys {
        for required_type_id in dependencies
            .get(&key.script_type_id())
            .into_iter()
            .flatten()
        {
            let required = EcsIrScriptKey::new(key.entity(), *required_type_id)?;
            if !keys.contains(&required) {
                continue;
            }
            let (before, after) = match direction {
                ScriptDependencyDirection::PrerequisitesFirst => (required, *key),
                ScriptDependencyDirection::DependentsFirst => (*key, required),
            };
            edges.push((
                *indices
                    .get(&before)
                    .expect("dependency endpoint came from the candidate set"),
                *indices
                    .get(&after)
                    .expect("dependency endpoint came from the candidate set"),
            ));
        }
    }

    let graph = DependencyGraph::new(keys_by_index.len(), edges)
        .expect("every dependency endpoint index came from the candidate set");
    let order = match graph.topological_order() {
        Ok(order) => order,
        Err(DependencyGraphError::Cycle { .. }) => {
            return Err(EcsIrServerError::ScriptDependencyCycle);
        }
        Err(DependencyGraphError::NodeOutOfBounds { .. }) => {
            unreachable!("topological ordering does not validate node bounds");
        }
    };
    Ok(order
        .into_iter()
        .map(|index| keys_by_index[index])
        .collect())
}

pub(super) fn order_peer_snapshot_candidates(
    membership: &ServerMembershipCache,
    candidates: &BTreeSet<EcsIrScriptKey>,
    baseline: &PeerBaseline,
) -> Vec<EcsIrScriptKey> {
    let mut unknown = Vec::new();
    let mut known = Vec::new();
    for key in candidates {
        let ranked = (membership.rank(*key), *key);
        if baseline.script_fingerprints.contains_key(key) {
            known.push(ranked);
        } else {
            unknown.push(ranked);
        }
    }
    unknown.sort_unstable_by_key(|(rank, _)| *rank);
    known.sort_unstable_by_key(|(rank, _)| *rank);

    if let Some(cursor_rank) = baseline
        .script_scan_cursor
        .and_then(|cursor| membership.snapshot_ranks.get(&cursor).copied())
    {
        let split = known.partition_point(|(rank, _)| *rank <= cursor_rank);
        known.rotate_left(split);
    }
    unknown
        .into_iter()
        .chain(known)
        .map(|(_, key)| key)
        .collect()
}
