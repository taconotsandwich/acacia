use std::collections::{BTreeMap, BTreeSet};

use acacia_core::{DependencyGraph, DependencyGraphError};

use super::super::entity::NetworkEntityId;
use super::super::wire::NetworkScriptKey;
use super::baseline::PeerBaseline;
use super::current::CurrentScripts;
use super::errors::ServerReplicationError;

#[derive(Clone, Copy)]
pub(super) enum ScriptDependencyDirection {
    PrerequisitesFirst,
    DependentsFirst,
}

pub(super) fn validate_script_dependencies(
    current: &CurrentScripts,
    entities: impl IntoIterator<Item = NetworkEntityId>,
) -> Result<(), ServerReplicationError> {
    for (key, _) in entities.into_iter().flat_map(|entity| current.scripts_of(entity)) {
        for required_type_id in &current.dependencies[&key.script_type_id()] {
            let required = NetworkScriptKey::new(key.entity(), *required_type_id)?;
            if !current.scripts.contains_key(&required) {
                return Err(ServerReplicationError::MissingRequiredScript {
                    entity: key.entity(),
                    script_type_id: key.script_type_id(),
                    required_type_id: *required_type_id,
                });
            }
        }
    }
    Ok(())
}

/// The place of each script type among the scripts of one entity, after the
/// types it requires. It serves an entity with only some of the types too,
/// because such an entity has everything that they require.
pub(super) fn rank_script_types(
    dependencies: &BTreeMap<u64, Vec<u64>>,
) -> Result<BTreeMap<u64, usize>, ServerReplicationError> {
    let entity = NetworkEntityId::new(1).expect("one is an identity");
    let keys = dependencies
        .keys()
        .map(|script_type_id| NetworkScriptKey::new(entity, *script_type_id))
        .collect::<Result<_, _>>()?;
    let order = order_script_keys(keys, dependencies, ScriptDependencyDirection::PrerequisitesFirst)?;
    Ok(order
        .into_iter()
        .enumerate()
        .map(|(rank, key)| (key.script_type_id(), rank))
        .collect())
}

pub(super) fn order_script_keys(
    keys: BTreeSet<NetworkScriptKey>,
    dependencies: &BTreeMap<u64, Vec<u64>>,
    direction: ScriptDependencyDirection,
) -> Result<Vec<NetworkScriptKey>, ServerReplicationError> {
    let keys_by_index = keys.iter().copied().collect::<Vec<_>>();
    let indices = keys_by_index
        .iter()
        .copied()
        .enumerate()
        .map(|(index, key)| (key, index))
        .collect::<BTreeMap<_, _>>();
    let mut edges = Vec::new();
    for key in &keys {
        for required_type_id in dependencies.get(&key.script_type_id()).into_iter().flatten() {
            let required = NetworkScriptKey::new(key.entity(), *required_type_id)?;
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
            return Err(ServerReplicationError::ScriptDependencyCycle);
        }
        Err(DependencyGraphError::NodeOutOfBounds { .. }) => {
            unreachable!("topological ordering does not validate node bounds");
        }
    };
    Ok(order.into_iter().map(|index| keys_by_index[index]).collect())
}

pub(super) fn order_peer_snapshot_candidates(
    current: &CurrentScripts,
    candidates: &BTreeSet<NetworkScriptKey>,
    baseline: &PeerBaseline,
) -> Vec<NetworkScriptKey> {
    let mut unknown = Vec::new();
    let mut known = Vec::new();
    for key in candidates {
        let ranked = (current.rank(*key), *key);
        if baseline.scripts.contains_key(key) {
            known.push(ranked);
        } else {
            unknown.push(ranked);
        }
    }
    unknown.sort_unstable_by_key(|(rank, _)| *rank);
    known.sort_unstable_by_key(|(rank, _)| *rank);

    if let Some(cursor_rank) = baseline
        .script_scan_cursor
        .filter(|cursor| current.scripts.contains_key(cursor))
        .map(|cursor| current.rank(cursor))
    {
        let split = known.partition_point(|(rank, _)| *rank <= cursor_rank);
        known.rotate_left(split);
    }
    unknown.into_iter().chain(known).map(|(_, key)| key).collect()
}
