use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::World;

use crate::core::net::{NetworkSession, SessionState};
use crate::core::sender::Sender;
use crate::replication::acks::ReplicationAcks;
use crate::replication::entity::NetworkEntityId;
use crate::replication::registry::ReplicationRegistry;
use crate::replication::ticks::{ReplicationClock, ReplicationTicks};
use crate::replication::wire::{
    varint_len, DeltaEntry, ReplicationMessage, MAX_REPLICATION_ENTRIES_PER_MESSAGE,
    MAX_STRUCTURAL_ENTITIES_PER_MESSAGE,
};

use super::server_identity;
use super::server_removal;
use super::server_send;
use super::state::{
    CacheEntry, ReplicationBudgets, ReplicationChangeReader, ReplicationRemovals, ReplicationState,
};

#[cfg(test)]
pub(super) use super::server_send::send_outbound_with;

pub(super) struct PendingUpdate {
    pub(super) entity: Entity,
    pub(super) component: ComponentTypeId,
    pub(super) bytes: Arc<[u8]>,
    pub(super) replace_existing: bool,
    pub(super) schedule_heartbeat: bool,
}

struct OutboundBatch {
    conn: crate::core::net::ConnectionId,
    message: ReplicationMessage,
    pending: Vec<PendingUpdate>,
    removed_components: Vec<(Entity, ComponentTypeId)>,
    entering: Vec<(NetworkEntityId, Entity)>,
    leaving: Vec<(NetworkEntityId, Entity)>,
}

// ---------------------------------------------------------------------------
// Server-side: NetSync
// ---------------------------------------------------------------------------

/// One pass of the server-side replication system. Runs as an exclusive
/// system in `LateUpdate` inside the `net_sync` set.
///
/// Steps (mirrors spec lines 522-526):
///   1. Advance the replication clock.
///   2. Consume added/changed rows and queued removals into persistent state.
///   3. For each connection, build deltas only for its dirty membership keys.
///   4. Ship via the typed `Sender<ReplicationMessage>` stored as a resource
///      by the plugin builder.
pub(crate) fn net_sync_server(world: &mut World) {
    if world.get_resource::<ReplicationRegistry>().is_none() {
        return;
    }
    if world.get_resource::<Sender<ReplicationMessage>>().is_none() {
        return;
    }
    if world.get_resource::<ReplicationTicks>().is_none() {
        return;
    }
    if world.get_resource::<ReplicationState>().is_none()
        || world.get_resource::<ReplicationRemovals>().is_none()
        || world.get_resource::<ReplicationAcks>().is_none()
    {
        return;
    }

    if let Some(session) = world.get_resource::<NetworkSession>() {
        if session.status().state == SessionState::Stopped {
            static STOPPED_SESSION_WARN: std::sync::Once = std::sync::Once::new();
            STOPPED_SESSION_WARN.call_once(|| {
                tracing::warn!(
                    "replication server is ticking against a stopped NetworkSession; \
                     call NetworkSession::start_server before running the app"
                );
            });
        }
    }

    let registered_types: Vec<(
        acacia_core::ComponentTypeId,
        crate::replication::registry::EncodeFullFn,
        crate::replication::wire::ReplicatedTypeId,
    )> = world
        .resource::<ReplicationRegistry>()
        .iter()
        .map(|r| (r.rust_type_id, r.encode_full.clone(), r.wire_id))
        .collect();
    let wire_ids_by_rust: HashMap<ComponentTypeId, _> = registered_types
        .iter()
        .map(|(rust_type_id, _, wire_id)| (*rust_type_id, *wire_id))
        .collect();

    let tick = {
        let clock = match world.get_resource_mut::<ReplicationClock>() {
            Some(c) => c,
            None => return,
        };
        clock.advance()
    };

    let change_read = match world.get_resource::<ReplicationChangeReader>() {
        Some(reader) => world.change_read(&reader.0),
        None => return,
    };

    let removals: Vec<_> = world
        .resource_mut::<ReplicationRemovals>()
        .drain()
        .collect();
    for key in removals {
        world.resource_mut::<ReplicationState>().invalidate(key);
        world
            .resource_mut::<ReplicationTicks>()
            .remove(key.0, key.1);
        world
            .resource_mut::<ReplicationAcks>()
            .queue_component_removal(key);
    }

    let mut scratch: Vec<u8> = Vec::new();
    let mut changed_entities: Vec<Entity> = Vec::new();
    for (rust_tid, encode_full, wire_id) in &registered_types {
        changed_entities.clear();
        changed_entities.extend(
            world
                .iter_component_changes_by_id(*rust_tid, change_read)
                .map(|change| change.entity),
        );
        for entity in changed_entities.iter().copied() {
            scratch.clear();
            if !encode_full(world, entity, &mut scratch) {
                continue;
            }
            let key = (entity, *rust_tid);
            let bytes: std::sync::Arc<[u8]> = Arc::from(scratch.as_slice());
            world.resource_mut::<ReplicationState>().insert(
                key,
                CacheEntry {
                    bytes,
                    wire_id: *wire_id,
                },
            );
            world
                .resource_mut::<ReplicationTicks>()
                .mark_changed(entity, *rust_tid, tick);
            let acks = world.resource_mut::<ReplicationAcks>();
            acks.cancel_component_removal(key);
            acks.mark_dirty(key);
        }
    }

    world
        .resource_mut::<ReplicationChangeReader>()
        .0
        .commit(change_read);

    let Some(identity) = server_identity::prepare(world) else {
        return;
    };

    let connections = world.resource::<NetworkSession>().connections();
    if connections.is_empty() {
        return;
    }

    let uninitialized_connections: Vec<_> = {
        let acks = world.resource::<ReplicationAcks>();
        connections
            .iter()
            .filter(|conn| {
                !acks
                    .get(**conn)
                    .is_some_and(|state| state.membership_initialized())
            })
            .copied()
            .collect()
    };
    if !uninitialized_connections.is_empty() {
        let membership: Vec<_> = world.resource::<ReplicationState>().keys().collect();
        let acks = world.resource_mut::<ReplicationAcks>();
        for conn in uninitialized_connections {
            acks.ensure(conn)
                .initialize_membership(membership.iter().copied());
        }
    }

    // Interest gating: when `feature = "interest"` is on AND the
    // `InterestTracker` resource is installed, we additionally snapshot
    // each connection's current relevancy set. Entries whose entity is
    // not in the set are skipped during the delta build below. The
    // tracker's `update` system runs in `LateUpdate` before this one (by
    // convention; see `interest/plugin.rs::build` and the AllPlugins
    // ordering note).
    #[cfg(feature = "interest")]
    let relevancy_sets: std::collections::HashMap<
        crate::core::net::ConnectionId,
        std::collections::HashSet<Entity>,
    > = {
        match world.get_resource::<crate::interest::InterestTracker>() {
            Some(tracker) => connections
                .iter()
                // Only include clients the tracker knows about (registered
                // via `add_client`). Unregistered clients receive everything.
                .filter(|conn| tracker.has_client(**conn))
                .map(|conn| {
                    let set: std::collections::HashSet<Entity> =
                        tracker.client_set(*conn).collect();
                    (*conn, set)
                })
                .collect(),
            None => std::collections::HashMap::new(),
        }
    };

    #[cfg(feature = "interest")]
    {
        let relevancy_changes: Vec<_> = {
            let acks = world.resource_mut::<ReplicationAcks>();
            connections
                .iter()
                .map(|conn| {
                    let (entered, became_unrestricted) =
                        acks.replace_connection_relevancy(*conn, relevancy_sets.get(conn));
                    (*conn, entered, became_unrestricted)
                })
                .collect()
        };
        for (conn, entered, became_unrestricted) in relevancy_changes {
            let keys: Vec<_> = if became_unrestricted {
                world.resource::<ReplicationState>().keys().collect()
            } else {
                let state = world.resource::<ReplicationState>();
                entered
                    .into_iter()
                    .flat_map(|entity| state.keys_for_entity(entity))
                    .collect()
            };
            if !keys.is_empty() {
                world
                    .resource_mut::<ReplicationAcks>()
                    .ensure(conn)
                    .mark_all_dirty(keys);
            }
        }
    }

    let budgets = world
        .get_resource::<ReplicationBudgets>()
        .map(|budgets| *budgets)
        .unwrap_or_default();
    let max_message_frame_bytes = budgets
        .max_frame_bytes_per_message
        .min(crate::core::codec::MAX_FRAME_BYTES);
    let conn_states: Vec<(
        crate::core::net::ConnectionId,
        usize,
        usize,
        bool,
        Vec<_>,
        Vec<_>,
    )> = {
        let acks = world.resource_mut::<ReplicationAcks>();
        connections
            .iter()
            .map(|conn| {
                let state = acks.ensure(*conn);
                state.configure_pending_limits(
                    budgets.max_pending_entries_per_connection,
                    budgets.max_pending_snapshot_bytes_per_connection,
                );
                let pending_count = state.pending_records().len();
                let pending_bytes = state.pending_snapshot_bytes();
                let heartbeat_due = state.heartbeat_due();
                let candidates =
                    state.take_dirty_keys(budgets.max_candidates_per_connection_per_tick);
                let removal_candidates = state.component_removal_keys().collect();
                (
                    *conn,
                    pending_count,
                    pending_bytes,
                    heartbeat_due,
                    candidates,
                    removal_candidates,
                )
            })
            .collect()
    };

    let mut outbound = Vec::<OutboundBatch>::new();
    let mut dirty_requeues = Vec::new();

    for (
        conn,
        pending_count,
        pending_snapshot_bytes,
        heartbeat_due,
        candidates,
        removal_candidates,
    ) in &conn_states
    {
        // Per-connection relevancy filter. None => no interest gating in
        // effect for this conn (either feature off, tracker missing, or
        // the conn has no registered relevancy set). Some(empty) means
        // "the tracker explicitly tracks this client but nothing is
        // relevant"; in that case we ship nothing.
        #[cfg(feature = "interest")]
        let relevancy: Option<&std::collections::HashSet<Entity>> = relevancy_sets.get(conn);

        #[cfg(feature = "interest")]
        let desired_entities = identity.desired_entities(relevancy);
        #[cfg(not(feature = "interest"))]
        let desired_entities = identity.desired_entities(None);
        let identity_plan = server_identity::plan_connection(
            world,
            *conn,
            &identity,
            &desired_entities,
            tick,
            max_message_frame_bytes,
        );
        let leaving = identity_plan.leaving.clone();
        let despawns: Vec<_> = leaving.iter().map(|(network_id, _)| *network_id).collect();

        let mut message = ReplicationMessage {
            tick,
            spawns: Vec::new(),
            despawns,
            removals: Vec::new(),
            entries: Vec::new(),
        };
        let mut entering = Vec::new();
        let mut entering_entities = HashSet::new();
        let mut message_frame_bytes = message.encoded_frame_len();
        let removal_plan = server_removal::plan(
            &identity,
            &identity_plan,
            &desired_entities,
            removal_candidates,
            &wire_ids_by_rust,
            max_message_frame_bytes.saturating_sub(message_frame_bytes),
        );
        message_frame_bytes = message_frame_bytes.saturating_add(removal_plan.encoded_bytes);
        message.removals = removal_plan.wire;
        let mut pending_updates: Vec<PendingUpdate> = Vec::new();
        let mut projected_pending_count = *pending_count;
        let mut projected_pending_bytes = *pending_snapshot_bytes;
        let mut deferred_keys = Vec::new();

        for (entity, rust_tid) in candidates {
            // Interest gating: when the tracker is present and the client
            // has a registered relevancy set, drop entities that are not
            // in the set. Clients with no registered set receive everything.
            #[cfg(feature = "interest")]
            if let Some(set) = relevancy {
                if !set.contains(entity) {
                    continue;
                }
            }

            let key = (*entity, *rust_tid);
            if message.entries.len()
                >= budgets
                    .max_entries_per_message
                    .min(MAX_REPLICATION_ENTRIES_PER_MESSAGE)
            {
                deferred_keys.push(key);
                continue;
            }
            let Some((wire_id, current_bytes)) = world
                .resource::<ReplicationState>()
                .by_key
                .get(&key)
                .map(|entry| (entry.wire_id, entry.bytes.clone()))
            else {
                continue;
            };
            let Some(network_id) = identity.network_id(*entity) else {
                deferred_keys.push(key);
                continue;
            };
            let is_spawn = identity_plan.is_spawn(*entity, network_id);

            let (baseline, pending_bytes) = {
                let acks = world.resource::<ReplicationAcks>();
                let state = acks.get(*conn).unwrap();
                (
                    state.baselines.get(&key).cloned(),
                    state.latest_pending_bytes(key).cloned(),
                )
            };
            let replace_existing = pending_bytes.is_some();
            let has_acknowledged_baseline = baseline.is_some();
            if baseline.is_some() && replace_existing {
                continue;
            }
            if !is_spawn
                && baseline.is_none()
                && pending_bytes
                    .as_ref()
                    .is_some_and(|pending| *pending == current_bytes)
            {
                continue;
            }
            let previous_bytes = pending_bytes.as_ref().map_or(0, |bytes| bytes.len());
            let candidate_count = projected_pending_count + usize::from(!replace_existing);
            let candidate_bytes = projected_pending_bytes
                .saturating_sub(previous_bytes)
                .saturating_add(current_bytes.len());
            if candidate_count > budgets.max_pending_entries_per_connection
                || candidate_bytes > budgets.max_pending_snapshot_bytes_per_connection
            {
                deferred_keys.push(key);
                continue;
            }

            let (full, payload) = if is_spawn {
                (true, current_bytes.to_vec())
            } else if let Some(baseline_bytes) = baseline {
                let encode_delta = world
                    .resource::<ReplicationRegistry>()
                    .by_rust(*rust_tid)
                    .map(|record| record.encode_delta.clone());
                if let Some(encode_delta) = encode_delta {
                    match encode_delta(world, *entity, baseline_bytes.as_ref()) {
                        // With an acknowledged baseline, an equal-sized delta
                        // preserves field-level wire semantics at no byte cost.
                        // A larger delta still falls back to the full snapshot.
                        Some(delta) if delta.len() <= current_bytes.len() => (false, delta),
                        Some(_) => (true, current_bytes.to_vec()),
                        None => continue,
                    }
                } else {
                    continue;
                }
            } else {
                (true, current_bytes.to_vec())
            };

            let entry = DeltaEntry {
                entity: network_id,
                type_id: wire_id.raw(),
                full,
                payload,
            };
            let adds_spawn = is_spawn && !entering_entities.contains(entity);
            let spawn_bytes = if adds_spawn {
                let next_count = message.spawns.len() + 1;
                network_id.encoded_len().saturating_add(
                    varint_len(next_count as u64)
                        .saturating_sub(varint_len(message.spawns.len() as u64)),
                )
            } else {
                0
            };
            let single_entry_frame_bytes = ReplicationMessage::single_entry_frame_len(
                tick,
                entry.entity,
                entry.type_id,
                entry.payload.len(),
            )
            .saturating_add(if adds_spawn {
                network_id.encoded_len()
            } else {
                0
            });
            if single_entry_frame_bytes > crate::core::codec::MAX_FRAME_BYTES {
                world
                    .resource_mut::<ReplicationAcks>()
                    .ensure(*conn)
                    .mark_oversized(key);
                tracing::warn!(
                    target: "acacia_net::replication",
                    "quarantined oversized replication value for {key:?}"
                );
                continue;
            }
            if single_entry_frame_bytes > max_message_frame_bytes {
                deferred_keys.push(key);
                continue;
            }
            let next_entry_count = message.entries.len() + 1;
            let candidate_frame_bytes = message_frame_bytes
                .saturating_add(spawn_bytes)
                .saturating_add(entry.encoded_len())
                .saturating_add(
                    varint_len(next_entry_count as u64)
                        .saturating_sub(varint_len(message.entries.len() as u64)),
                );
            if candidate_frame_bytes > max_message_frame_bytes {
                deferred_keys.push(key);
                continue;
            }
            message_frame_bytes = candidate_frame_bytes;
            message.entries.push(entry);
            if adds_spawn {
                entering_entities.insert(*entity);
                entering.push((network_id, *entity));
                message.spawns.push(network_id);
            }
            pending_updates.push(PendingUpdate {
                entity: *entity,
                component: *rust_tid,
                bytes: current_bytes,
                replace_existing,
                schedule_heartbeat: is_spawn || !has_acknowledged_baseline,
            });
            projected_pending_count = candidate_count;
            projected_pending_bytes = candidate_bytes;
        }

        if !deferred_keys.is_empty() {
            dirty_requeues.push((*conn, deferred_keys));
        }

        debug_assert!(message.spawns.len() <= MAX_STRUCTURAL_ENTITIES_PER_MESSAGE);
        debug_assert_eq!(message_frame_bytes, message.encoded_frame_len());
        let removed_components = removal_plan.keys;
        if (!message.spawns.is_empty()
            || !message.despawns.is_empty()
            || !message.removals.is_empty()
            || !message.entries.is_empty()
            || *heartbeat_due)
            && message_frame_bytes <= max_message_frame_bytes
        {
            outbound.push(OutboundBatch {
                conn: *conn,
                message,
                pending: pending_updates,
                removed_components,
                entering,
                leaving,
            });
        }
    }

    // Ship messages first. Pending state represents only payloads accepted by
    // the runtime queue; failed sends remain dirty and are retried next tick.
    let sender = world.resource::<Sender<ReplicationMessage>>().clone();
    {
        let acks = world.resource_mut::<ReplicationAcks>();
        for (conn, keys) in dirty_requeues {
            acks.ensure(conn).requeue_dirty(keys);
        }
    }
    for batch in outbound {
        if let Err(error) = server_identity::check_capacity(
            world,
            batch.conn,
            batch.entering.len(),
            batch.leaving.len(),
        ) {
            world
                .resource_mut::<ReplicationAcks>()
                .ensure(batch.conn)
                .requeue_dirty(
                    batch
                        .pending
                        .iter()
                        .map(|update| (update.entity, update.component)),
                );
            tracing::error!(
                target: "acacia_net::replication",
                "cannot extend network entity mappings for {:?}: {error}",
                batch.conn
            );
            continue;
        }

        let sent = {
            let state = world.resource_mut::<ReplicationAcks>().ensure(batch.conn);
            server_send::send_message_with(
                state,
                batch.conn,
                batch.message,
                batch.pending,
                |conn, message| sender.send_ref(conn, message),
            )
        };
        let sent = match sent {
            Ok(Some(sent)) => sent,
            Ok(None) => continue,
            Err(error) => {
                tracing::warn!(
                    target: "acacia_net::replication",
                    "net_sync send to {:?}: {error}",
                    batch.conn
                );
                continue;
            }
        };

        server_identity::commit(
            world,
            identity.registry_instance,
            batch.conn,
            &sent.message,
            &batch.entering,
            &batch.leaving,
        );
        let state = world.resource_mut::<ReplicationAcks>().ensure(batch.conn);
        state.commit_component_removals(batch.removed_components);
        for (network_id, entity) in batch.leaving {
            if sent.message.despawns.contains(&network_id) {
                state.forget_entity(entity);
            }
        }
        server_send::commit_pending_updates(state, sent.message.tick, sent.pending);
        state.requeue_dirty(
            sent.deferred
                .iter()
                .map(|update| (update.entity, update.component)),
        );
    }
}
