use std::collections::{BTreeSet, HashSet};
use std::num::NonZeroU64;

use acacia_ecs::World;

use crate::core::net::ConnectionId;

use super::super::bridge::ReplicationBridgeSession;
use super::super::ecs_ir_wire::EcsIrScriptKey;
use super::super::script::ScriptReplicationCatalog;
use super::baseline::{
    MaterializedSnapshot, PeerBaseline, ScriptSnapshotFingerprint, SnapshotMaterializationCache,
};
use super::chunk::{flush_chunk, push_change, Change, InitialSpawn, PendingChunk};
use super::current::{CurrentScripts, RuntimeScriptStorage};
use super::errors::EcsIrServerError;
use super::membership::{
    DesiredPeerMembership, InterestSourceRevision, ServerEmitWork, ServerMembershipCache,
};
use super::ordering::{
    order_peer_snapshot_candidates, order_script_keys, ScriptDependencyDirection,
};
use super::references::{materialize_script_snapshot, ServerReferenceIdentities};
use super::report::PeerEmission;

#[allow(clippy::too_many_arguments)]
pub(super) fn emit_peer(
    peer: ConnectionId,
    baseline: &mut PeerBaseline,
    world: &World,
    catalog: &ScriptReplicationCatalog,
    current: &CurrentScripts,
    membership: &ServerMembershipCache,
    peer_current: bool,
    desired: Option<&DesiredPeerMembership>,
    membership_revision: NonZeroU64,
    interest_source: InterestSourceRevision,
    dirty: &BTreeSet<EcsIrScriptKey>,
    full_resync: bool,
    snapshot_cache: &mut SnapshotMaterializationCache,
    reference_identities: &mut ServerReferenceIdentities,
    bridge: &ReplicationBridgeSession,
    work: &mut ServerEmitWork,
    report: &mut PeerEmission,
) -> Result<(), EcsIrServerError> {
    let (spawns, despawns, removals) = if peer_current {
        (Vec::new(), Vec::new(), Vec::new())
    } else {
        let desired = desired.expect("stale peer has desired membership");
        work.peer_membership_keys_walked += desired.entities.len()
            + baseline.known_entities.len()
            + desired.scripts.len()
            + baseline.script_fingerprints.len();
        let spawns = desired
            .entities
            .difference(&baseline.known_entities)
            .copied()
            .collect::<Vec<_>>();
        let despawns = baseline
            .known_entities
            .difference(&desired.entities)
            .copied()
            .collect::<Vec<_>>();
        let structural = spawns
            .iter()
            .chain(&despawns)
            .copied()
            .collect::<HashSet<_>>();
        let removals = baseline
            .script_fingerprints
            .keys()
            .filter(|key| !desired.scripts.contains(key) && !structural.contains(&key.entity()))
            .copied()
            .collect::<BTreeSet<_>>();
        let removals = order_script_keys(
            removals,
            &current.dependencies,
            ScriptDependencyDirection::DependentsFirst,
        )?;
        (spawns, despawns, removals)
    };

    let force_all = !baseline.initialized || full_resync;
    let mut snapshots = if force_all {
        if peer_current {
            baseline.script_fingerprints.keys().copied().collect()
        } else {
            desired
                .expect("stale peer has desired membership")
                .scripts
                .clone()
        }
    } else if peer_current {
        BTreeSet::new()
    } else {
        desired
            .expect("stale peer has desired membership")
            .scripts
            .iter()
            .filter(|key| !baseline.script_fingerprints.contains_key(key))
            .copied()
            .collect()
    };
    snapshots.extend(
        dirty
            .iter()
            .filter(|key| {
                if peer_current {
                    baseline.known_entities.contains(&key.entity())
                } else {
                    desired
                        .expect("stale peer has desired membership")
                        .scripts
                        .contains(key)
                }
            })
            .copied(),
    );

    let time = world
        .get_resource::<acacia_scripting_core::time::TimeResource>()
        .map_or_else(Default::default, |time| *time);
    let time = super::super::ecs_ir_wire::EcsIrSnapshotTime::from_time(&time)?;
    let mut pending = PendingChunk::new(time);
    let spawned = spawns.iter().copied().collect::<BTreeSet<_>>();
    for entity in despawns {
        push_change(
            Change::Despawn(entity),
            peer,
            baseline,
            &mut pending,
            bridge,
            report,
            catalog,
        )?;
    }
    for key in removals {
        push_change(
            Change::Remove(key),
            peer,
            baseline,
            &mut pending,
            bridge,
            report,
            catalog,
        )?;
    }
    let visible = desired
        .map_or(&baseline.known_entities, |desired| &desired.entities)
        .clone();
    for members in super::nodes::ordered_spawn_groups(world, current, &spawns)? {
        let mut group = InitialSpawn {
            nodes: Vec::new(),
            scripts: Vec::new(),
            input_acks: Vec::new(),
        };
        for entity in members {
            group.nodes.push((
                super::super::EcsIrEntityOwner::new(entity, current.owners[&entity])?,
                super::nodes::snapshot(world, current, entity, &visible)?,
            ));
            if let Some(keys) = current.entity_scripts.get(&current.local_entities[&entity]) {
                for key in keys {
                    let snapshot = materialize_cached_snapshot(
                        world,
                        catalog,
                        *key,
                        current.scripts[key],
                        snapshot_cache,
                        reference_identities,
                    )?;
                    let ack = super::super::input_progress::server_ack(world, *key, peer);
                    group.input_acks.extend(ack);
                    group.scripts.push((
                        *key,
                        snapshot.fingerprint.with_input_ack(ack),
                        snapshot.bytes,
                    ));
                    snapshots.remove(key);
                }
            }
        }
        // Initial state is indivisible, including required scripts and the complete asset hierarchy.
        push_change(
            Change::Spawn(group),
            peer,
            baseline,
            &mut pending,
            bridge,
            report,
            catalog,
        )?;
    }

    let owner_updates = visible
        .iter()
        .filter(|id| !spawned.contains(id))
        .filter_map(|id| {
            let owner = current.owners.get(id)?;
            (baseline.owners.get(id) != Some(owner)).then_some((*id, *owner))
        })
        .collect::<Vec<_>>();
    for (entity, owner) in owner_updates {
        push_change(
            Change::Owner(super::super::EcsIrEntityOwner::new(entity, owner)?),
            peer,
            baseline,
            &mut pending,
            bridge,
            report,
            catalog,
        )?;
    }

    work.peer_snapshot_candidates_walked += snapshots.len();
    let ordered_snapshots = order_peer_snapshot_candidates(membership, &snapshots, baseline);
    emit_script_range(
        ordered_snapshots.into_iter(),
        peer,
        baseline,
        world,
        catalog,
        current,
        snapshot_cache,
        reference_identities,
        &mut pending,
        bridge,
        report,
    )?;
    flush_chunk(peer, baseline, &mut pending, bridge, report, catalog)?;
    baseline.initialized = true;
    baseline.fully_emitted_membership_revision = Some(membership_revision);
    baseline.fully_emitted_interest_source = Some(interest_source);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn emit_script_range(
    keys: impl Iterator<Item = EcsIrScriptKey>,
    peer: ConnectionId,
    baseline: &mut PeerBaseline,
    world: &World,
    catalog: &ScriptReplicationCatalog,
    current: &CurrentScripts,
    snapshot_cache: &mut SnapshotMaterializationCache,
    reference_identities: &mut ServerReferenceIdentities,
    pending: &mut PendingChunk,
    bridge: &ReplicationBridgeSession,
    report: &mut PeerEmission,
) -> Result<(), EcsIrServerError> {
    for key in keys {
        let snapshot = materialize_cached_snapshot(
            world,
            catalog,
            key,
            *current
                .scripts
                .get(&key)
                .expect("snapshot key came from current scripts"),
            snapshot_cache,
            reference_identities,
        )?;
        let ack = super::super::input_progress::server_ack(world, key, peer);
        let fingerprint = snapshot.fingerprint.with_input_ack(ack);
        if baseline.script_fingerprints.get(&key) == Some(&fingerprint) {
            advance_scan_cursor(baseline, pending, key);
            continue;
        }
        push_change(
            Change::Script(key, fingerprint, snapshot.bytes, ack),
            peer,
            baseline,
            pending,
            bridge,
            report,
            catalog,
        )?;
        pending.scan_cursor_after = Some(key);
    }
    Ok(())
}

fn advance_scan_cursor(
    baseline: &mut PeerBaseline,
    pending: &mut PendingChunk,
    cursor: EcsIrScriptKey,
) {
    if pending.is_empty() {
        baseline.script_scan_cursor = Some(cursor);
    } else {
        pending.scan_cursor_after = Some(cursor);
    }
}

fn materialize_cached_snapshot(
    world: &World,
    catalog: &ScriptReplicationCatalog,
    key: EcsIrScriptKey,
    runtime: RuntimeScriptStorage,
    cache: &mut SnapshotMaterializationCache,
    reference_identities: &mut ServerReferenceIdentities,
) -> Result<MaterializedSnapshot, EcsIrServerError> {
    if let Some(snapshot) = cache.get(key) {
        return Ok(snapshot);
    }
    cache.materializations = cache
        .materializations
        .checked_add(1)
        .ok_or(EcsIrServerError::CounterOverflow)?;
    let bytes = materialize_script_snapshot(world, catalog, key, runtime, reference_identities)?;
    let snapshot = MaterializedSnapshot {
        fingerprint: ScriptSnapshotFingerprint::from_encoded(&bytes),
        bytes,
    };
    cache.retain(key, &snapshot);
    Ok(snapshot)
}
