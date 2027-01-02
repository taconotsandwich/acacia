use std::collections::{BTreeSet, HashSet};
use std::num::NonZeroU64;

use acacia_ecs::World;

use crate::core::net::ConnectionId;

use super::super::bridge::ReplicationBridgeSession;
use super::super::script::ScriptReplicationCatalog;
use super::super::wire::NetworkScriptKey;
use super::baseline::PeerBaseline;
use super::chunk::{Change, InitialSpawn, PendingChunk, flush_chunk, push_change};
use super::current::CurrentScripts;
use super::errors::ServerReplicationError;
use super::membership::{DesiredPeerMembership, InterestSourceRevision, ServerEmitWork};
use super::ordering::{ScriptDependencyDirection, order_peer_snapshot_candidates, order_script_keys};
use super::references::ServerReferenceIdentities;
use super::report::PeerEmission;
use super::snapshots::{ScriptSnapshots, SentScript};

#[allow(clippy::too_many_arguments)]
pub(super) fn emit_peer(
    peer: ConnectionId,
    baseline: &mut PeerBaseline,
    world: &World,
    catalog: &ScriptReplicationCatalog,
    current: &CurrentScripts,
    peer_current: bool,
    desired: Option<&DesiredPeerMembership>,
    membership_revision: NonZeroU64,
    interest_source: InterestSourceRevision,
    dirty: &BTreeSet<NetworkScriptKey>,
    full_resync: bool,
    snapshots: &mut ScriptSnapshots,
    reference_identities: &mut ServerReferenceIdentities,
    bridge: &ReplicationBridgeSession,
    work: &mut ServerEmitWork,
    report: &mut PeerEmission,
) -> Result<(), ServerReplicationError> {
    let (spawns, despawns, mut removals) = if peer_current {
        (Vec::new(), Vec::new(), BTreeSet::new())
    } else {
        let desired = desired.expect("stale peer has desired membership");
        work.peer_membership_keys_walked +=
            desired.entities.len() + baseline.known_entities.len() + desired.scripts.len() + baseline.scripts.len();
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
        let structural = spawns.iter().chain(&despawns).copied().collect::<HashSet<_>>();
        let removals = baseline
            .scripts
            .keys()
            .filter(|key| !desired.scripts.contains(key) && !structural.contains(&key.entity()))
            .copied()
            .collect::<BTreeSet<_>>();
        (spawns, despawns, removals)
    };

    let force_all = !baseline.initialized || full_resync;
    let mut candidates = if force_all {
        if peer_current {
            baseline.scripts.keys().copied().collect()
        } else {
            desired.expect("stale peer has desired membership").scripts.clone()
        }
    } else if peer_current {
        BTreeSet::new()
    } else {
        desired
            .expect("stale peer has desired membership")
            .scripts
            .iter()
            .filter(|key| !baseline.scripts.contains_key(key))
            .copied()
            .collect()
    };
    let mut changed = dirty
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
        .copied()
        .collect::<BTreeSet<_>>();
    candidates.append(&mut changed);
    let missing = baseline
        .missing_scripts(current)
        .filter(|key| desired.is_none_or(|desired| desired.scripts.contains(key)))
        .collect::<Vec<_>>();
    // A client writes the fields of a script it has in place. So it has to lose
    // one that was attached again first, with all it keeps beside those fields.
    let replaced = missing
        .iter()
        .filter(|key| baseline.scripts.contains_key(key))
        .copied()
        .collect::<Vec<_>>();
    removals.extend(&replaced);
    candidates.extend(missing);
    let removals = order_script_keys(
        removals,
        &current.dependencies,
        ScriptDependencyDirection::DependentsFirst,
    )?;

    let time = world
        .get_resource::<acacia_app::Time>()
        .map(|time| super::super::wire::SnapshotTime::from_time(&time))
        .unwrap_or_else(|| {
            super::super::wire::SnapshotTime::from_time(&acacia_app::engine::TimeState::new().into_time())
        })?;
    let mut pending = PendingChunk::new(time);
    let owner_updates = baseline
        .missing_owners(current)
        .filter(|(id, _)| desired.is_none_or(|desired| desired.entities.contains(id)))
        .collect::<Vec<_>>();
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
    // Only a peer with new membership spawns anything.
    let none = BTreeSet::new();
    let visible = desired.map_or(&none, |desired| &desired.entities);
    for (root, members) in super::nodes::ordered_spawn_groups(world, current, &spawns)? {
        let mut group = InitialSpawn {
            nodes: Vec::new(),
            scripts: Vec::new(),
            input_acks: Vec::new(),
        };
        for entity in members {
            group.nodes.push((
                super::super::NetworkEntityOwner::new(entity, current.entities[&entity].owner)?,
                super::nodes::snapshot(world, current, entity, root, visible)?,
            ));
            for (key, runtime) in current.scripts_of(entity) {
                let sending = snapshots.revision;
                let state = snapshots.read(world, catalog, key, runtime, reference_identities)?;
                let ack = super::super::input_progress::server_ack(world, key, peer);
                group.input_acks.extend(ack);
                let sent = SentScript::new(runtime.insertion, sending, ack);
                group.scripts.push((key, sent, state.full()));
                candidates.remove(&key);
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

    for (entity, owner) in owner_updates {
        push_change(
            Change::Owner(super::super::NetworkEntityOwner::new(entity, owner)?),
            peer,
            baseline,
            &mut pending,
            bridge,
            report,
            catalog,
        )?;
    }

    if !replaced.is_empty() {
        // One batch cannot both remove a script and hold its snapshot.
        flush_chunk(peer, baseline, &mut pending, bridge, report, catalog)?;
    }
    work.peer_snapshot_candidates_walked += candidates.len();
    let ordered_candidates = order_peer_snapshot_candidates(current, &candidates, baseline);
    emit_script_range(
        ordered_candidates.into_iter(),
        peer,
        baseline,
        world,
        catalog,
        current,
        full_resync,
        snapshots,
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
    keys: impl Iterator<Item = NetworkScriptKey>,
    peer: ConnectionId,
    baseline: &mut PeerBaseline,
    world: &World,
    catalog: &ScriptReplicationCatalog,
    current: &CurrentScripts,
    full_resync: bool,
    snapshots: &mut ScriptSnapshots,
    reference_identities: &mut ServerReferenceIdentities,
    pending: &mut PendingChunk,
    bridge: &ReplicationBridgeSession,
    report: &mut PeerEmission,
) -> Result<(), ServerReplicationError> {
    for key in keys {
        let runtime = *current
            .scripts
            .get(&key)
            .expect("snapshot key came from current scripts");
        let sending = snapshots.revision;
        let state = snapshots.read(world, catalog, key, runtime, reference_identities)?;
        let ack = super::super::input_progress::server_ack(world, key, peer);
        let next = SentScript::new(runtime.insertion, sending, ack);
        let bytes = match baseline.scripts.get(&key) {
            Some(sent) if sent.input_ack == next.input_ack && !state.changed_since(sent.revision) => {
                advance_scan_cursor(baseline, pending, key);
                continue;
            }
            // A client that predicts can hold a value the server never changed, so
            // it gets every field while its input is acknowledged and once after.
            Some(sent) if !full_resync && sent.input_ack.is_none() && ack.is_none() => {
                state.changes_since(catalog, key.script_type_id(), sent.revision)
            }
            _ => state.full(),
        };
        push_change(
            Change::Script(key, next, bytes, ack),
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

fn advance_scan_cursor(baseline: &mut PeerBaseline, pending: &mut PendingChunk, cursor: NetworkScriptKey) {
    if pending.is_empty() {
        baseline.script_scan_cursor = Some(cursor);
    } else {
        pending.scan_cursor_after = Some(cursor);
    }
}
