use std::collections::{BTreeMap, BTreeSet};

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
    let mut indegrees = keys
        .iter()
        .copied()
        .map(|key| (key, 0usize))
        .collect::<BTreeMap<_, _>>();
    let mut outgoing = BTreeMap::<EcsIrScriptKey, Vec<EcsIrScriptKey>>::new();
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
            *indegrees
                .get_mut(&after)
                .expect("dependency endpoint came from the candidate set") += 1;
            outgoing.entry(before).or_default().push(after);
        }
    }

    let mut ready = indegrees
        .iter()
        .filter_map(|(key, indegree)| (*indegree == 0).then_some(*key))
        .collect::<BTreeSet<_>>();
    let mut ordered = Vec::with_capacity(keys.len());
    while let Some(key) = ready.pop_first() {
        ordered.push(key);
        if let Some(next_keys) = outgoing.get(&key) {
            for next in next_keys {
                let indegree = indegrees
                    .get_mut(next)
                    .expect("dependency endpoint came from the candidate set");
                *indegree -= 1;
                if *indegree == 0 {
                    ready.insert(*next);
                }
            }
        }
    }
    if ordered.len() != keys.len() {
        return Err(EcsIrServerError::ScriptDependencyCycle);
    }
    Ok(ordered)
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
