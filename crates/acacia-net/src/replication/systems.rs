//! Server-side `net_sync` and client-side `net_apply` systems.
//!
//! Per spec (the design notes) the entry points live in the `net_sync`
//! system set inside `LateUpdate`. The actual sync work needs `&mut World`
//! (it reads ECS columns and inspects the change journal), so it lives in an
//! exclusive system; a marker system in the named set lets ordering
//! configuration (`configure_set_order`) reference the set by name, matching
//! the W3 `net_drain` / `net_flush` pattern.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_core::{ComponentTypeId, Entity, Resource};
use acacia_ecs::{ChangeReader, Phase, ResMut, World};

use crate::core::error::NetError;
use crate::core::net::Net;
use crate::core::sender::Sender;
use crate::replication::acks::{cmp_tick, ClientAckCursor, ConnectionAckState, ReplicationAcks};
use crate::replication::registry::ReplicationRegistry;
use crate::replication::ticks::{ReplicationClock, ReplicationTicks};
use crate::replication::wire::{DeltaEntry, ReplicatedTypeId, ReplicationAck, ReplicationMessage};
use crate::NetInbox;

// ---------------------------------------------------------------------------
// Persistent membership and full snapshots keyed by `(Entity, ComponentTypeId)`.
// Changed rows replace their snapshot; unchanged rows require no encoding or
// snapshot rebuild. Component removal hooks evict entries explicitly.
// ---------------------------------------------------------------------------

#[derive(Default)]
pub struct ReplicationState {
    by_key: HashMap<(Entity, ComponentTypeId), CacheEntry>,
    by_entity: HashMap<Entity, HashSet<ComponentTypeId>>,
    /// Number of changed-row `encode_full` calls. Used by integration tests
    /// to assert that unchanged membership is not rebuilt.
    miss_count: usize,
}

struct CacheEntry {
    bytes: Arc<[u8]>,
    /// Wire-id this entity's component encoded as.
    wire_id: ReplicatedTypeId,
}

impl ReplicationState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of cached entries. Useful in tests.
    pub fn len(&self) -> usize {
        self.by_key.len()
    }

    /// Drop the cache entry for `(entity, type)`.
    pub fn invalidate(&mut self, key: (Entity, ComponentTypeId)) {
        if self.by_key.remove(&key).is_none() {
            return;
        }
        if let Some(components) = self.by_entity.get_mut(&key.0) {
            components.remove(&key.1);
            if components.is_empty() {
                self.by_entity.remove(&key.0);
            }
        }
    }

    fn insert(&mut self, key: (Entity, ComponentTypeId), entry: CacheEntry) {
        self.by_key.insert(key, entry);
        self.by_entity.entry(key.0).or_default().insert(key.1);
        self.miss_count = self.miss_count.saturating_add(1);
    }

    fn keys(&self) -> impl Iterator<Item = (Entity, ComponentTypeId)> + '_ {
        self.by_key.keys().copied()
    }

    #[cfg(feature = "interest")]
    fn keys_for_entity(
        &self,
        entity: Entity,
    ) -> impl Iterator<Item = (Entity, ComponentTypeId)> + '_ {
        self.by_entity
            .get(&entity)
            .into_iter()
            .flatten()
            .copied()
            .map(move |component| (entity, component))
    }

    #[cfg(test)]
    fn retain_membership(&mut self, membership: &HashSet<(Entity, ComponentTypeId)>) -> usize {
        let removed: Vec<_> = self
            .by_key
            .keys()
            .filter(|key| !membership.contains(key))
            .copied()
            .collect();
        let count = removed.len();
        for key in removed {
            self.invalidate(key);
        }
        count
    }

    /// W10 #6: total number of `encode_full` calls observed by
    /// `net_sync_server` since the state was created.
    /// Public for use by integration tests in `tests/replication.rs`;
    /// production code reads only [`Self::len`] / [`Self::invalidate`].
    pub fn miss_count(&self) -> usize {
        self.miss_count
    }
}

impl Resource for ReplicationState {}

pub type EncodeFullCache = ReplicationState;

#[derive(Debug, Clone, Copy)]
pub struct ReplicationBudgets {
    pub max_pending_entries_per_connection: usize,
    pub max_pending_snapshot_bytes_per_connection: usize,
    pub max_candidates_per_connection_per_tick: usize,
    pub max_entries_per_message: usize,
    pub max_frame_bytes_per_message: usize,
}

impl Default for ReplicationBudgets {
    fn default() -> Self {
        Self {
            max_pending_entries_per_connection: crate::replication::acks::MAX_PENDING_PER_CONN,
            max_pending_snapshot_bytes_per_connection:
                crate::replication::acks::MAX_PENDING_BYTES_PER_CONN,
            max_candidates_per_connection_per_tick: crate::replication::acks::MAX_PENDING_PER_CONN,
            max_entries_per_message: crate::replication::acks::MAX_PENDING_PER_CONN,
            max_frame_bytes_per_message: crate::core::codec::MAX_FRAME_BYTES,
        }
    }
}

impl Resource for ReplicationBudgets {}

#[derive(Default)]
pub(crate) struct ReplicationRemovals {
    keys: HashSet<(Entity, ComponentTypeId)>,
}

impl ReplicationRemovals {
    pub(crate) fn record(&mut self, entity: Entity, component: ComponentTypeId) {
        self.keys.insert((entity, component));
    }

    fn drain(&mut self) -> impl Iterator<Item = (Entity, ComponentTypeId)> + '_ {
        self.keys.drain()
    }
}

impl Resource for ReplicationRemovals {}

/// Persistent reader for replication's independent view of ECS changes.
pub struct ReplicationChangeReader(pub ChangeReader);

impl Resource for ReplicationChangeReader {}

struct PendingUpdate {
    entity: Entity,
    component: ComponentTypeId,
    bytes: Arc<[u8]>,
    replace_existing: bool,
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

    let registered_types: Vec<(
        acacia_core::ComponentTypeId,
        crate::replication::registry::EncodeFullFn,
        crate::replication::wire::ReplicatedTypeId,
    )> = world
        .resource::<ReplicationRegistry>()
        .iter()
        .map(|r| (r.rust_type_id, r.encode_full.clone(), r.wire_id))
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
            .remove_membership(key);
    }

    for (rust_tid, encode_full, wire_id) in &registered_types {
        let changed_entities: Vec<Entity> = world
            .iter_component_changes_by_id(*rust_tid, change_read)
            .map(|change| change.entity)
            .collect();
        for entity in changed_entities {
            let Some(component) = world.get_component_ptr_by_id(entity, *rust_tid) else {
                continue;
            };
            let key = (entity, *rust_tid);
            let bytes = Arc::from(encode_full(component));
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
            world.resource_mut::<ReplicationAcks>().mark_dirty(key);
        }
    }

    world
        .resource_mut::<ReplicationChangeReader>()
        .0
        .commit(change_read);

    let connections = world.resource::<Net>().connections();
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
                // via `add_client`). Unregistered clients keep the
                // backwards-compatible behaviour of receiving everything.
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
        .copied()
        .unwrap_or_default();
    let max_message_frame_bytes = budgets
        .max_frame_bytes_per_message
        .min(crate::core::codec::MAX_FRAME_BYTES);
    let conn_states: Vec<(crate::core::net::ConnectionId, usize, usize, Vec<_>)> = {
        let acks = world.resource_mut::<ReplicationAcks>();
        connections
            .iter()
            .map(|conn| {
                let state = acks.ensure(*conn);
                state.configure_pending_limits(
                    budgets.max_pending_entries_per_connection,
                    budgets.max_pending_snapshot_bytes_per_connection,
                );
                let pending_count = state.pending.len();
                let pending_bytes = state.pending_snapshot_bytes();
                let candidates =
                    state.take_dirty_keys(budgets.max_candidates_per_connection_per_tick);
                (*conn, pending_count, pending_bytes, candidates)
            })
            .collect()
    };

    // For each connection, build the list of outgoing entries.
    let mut outbound: Vec<(
        crate::core::net::ConnectionId,
        ReplicationMessage,
        Vec<PendingUpdate>,
    )> = Vec::new();
    let mut dirty_requeues = Vec::new();

    for (conn, pending_count, pending_snapshot_bytes, candidates) in &conn_states {
        // Per-connection relevancy filter. None => no interest gating in
        // effect for this conn (either feature off, tracker missing, or
        // the conn has no registered relevancy set). Some(empty) means
        // "the tracker explicitly tracks this client but nothing is
        // relevant"; in that case we ship nothing.
        #[cfg(feature = "interest")]
        let relevancy: Option<&std::collections::HashSet<Entity>> = relevancy_sets.get(conn);

        let mut entries: Vec<DeltaEntry> = Vec::new();
        let mut message_frame_bytes =
            crate::core::codec::FRAME_HEADER_BYTES + ReplicationMessage::FIXED_ENCODED_BYTES;
        let mut pending_updates: Vec<PendingUpdate> = Vec::new();
        let mut projected_pending_count = *pending_count;
        let mut projected_pending_bytes = *pending_snapshot_bytes;
        let mut deferred_keys = Vec::new();

        for (entity, rust_tid) in candidates {
            // Interest gating: when the tracker is present and the client
            // has a registered relevancy set, drop entities that are not
            // in the set. Clients with no registered set continue to
            // receive everything (backwards-compatible default).
            #[cfg(feature = "interest")]
            if let Some(set) = relevancy {
                if !set.contains(entity) {
                    continue;
                }
            }

            let key = (*entity, *rust_tid);
            if entries.len() >= budgets.max_entries_per_message {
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

            let (baseline, pending_bytes) = {
                let state = world.resource::<ReplicationAcks>().get(*conn).unwrap();
                (
                    state.baselines.get(&key).cloned(),
                    state.latest_pending_bytes(key).cloned(),
                )
            };
            let replace_existing = pending_bytes.is_some();
            if baseline.is_some() && replace_existing {
                continue;
            }
            if baseline.is_none()
                && pending_bytes
                    .as_ref()
                    .is_some_and(|pending| *pending == current_bytes)
            {
                continue;
            }
            if baseline.is_none()
                && ReplicationMessage::single_entry_frame_len(current_bytes.len())
                    > max_message_frame_bytes
            {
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

            let (full, payload) = if let Some(baseline_bytes) = baseline {
                let encode_delta = world
                    .resource::<ReplicationRegistry>()
                    .by_rust(*rust_tid)
                    .map(|record| record.encode_delta.clone());
                if let (Some(ptr), Some(encode_delta)) = (
                    world.get_component_ptr_by_id(*entity, *rust_tid),
                    encode_delta,
                ) {
                    match encode_delta(ptr, baseline_bytes.as_ref()) {
                        Some(delta) if delta.len() < current_bytes.len() => (false, delta),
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
                entity: entity_bits(*entity),
                type_id: wire_id.raw(),
                full,
                payload,
            };
            if ReplicationMessage::single_entry_frame_len(entry.payload.len())
                > max_message_frame_bytes
            {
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
            let candidate_frame_bytes = message_frame_bytes.saturating_add(entry.encoded_len());
            if candidate_frame_bytes > max_message_frame_bytes {
                deferred_keys.push(key);
                continue;
            }
            message_frame_bytes = candidate_frame_bytes;
            entries.push(entry);
            pending_updates.push(PendingUpdate {
                entity: *entity,
                component: *rust_tid,
                bytes: current_bytes,
                replace_existing,
            });
            projected_pending_count = candidate_count;
            projected_pending_bytes = candidate_bytes;
        }

        if !deferred_keys.is_empty() {
            dirty_requeues.push((*conn, deferred_keys));
        }

        if !entries.is_empty() {
            outbound.push((*conn, ReplicationMessage { tick, entries }, pending_updates));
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
    for (conn, msg, pending) in outbound {
        let result = {
            let state = world.resource_mut::<ReplicationAcks>().ensure(conn);
            send_outbound_with(state, conn, msg, pending, |conn, msg| {
                sender.send_ref(conn, msg)
            })
        };
        if let Err(e) = result {
            tracing::warn!(target: "acacia_net::replication", "net_sync send to {conn:?}: {e}");
        }
    }
}

fn send_outbound_with(
    state: &mut ConnectionAckState,
    conn: crate::core::net::ConnectionId,
    mut message: ReplicationMessage,
    mut pending: Vec<PendingUpdate>,
    mut send: impl FnMut(crate::core::net::ConnectionId, &ReplicationMessage) -> Result<(), NetError>,
) -> Result<(), NetError> {
    let tick = message.tick;
    let mut deferred_tail = Vec::new();
    debug_assert_eq!(message.entries.len(), pending.len());
    debug_assert!(
        pending
            .iter()
            .filter(|update| !update.replace_existing)
            .count()
            <= state.available_pending_slots()
    );
    loop {
        match send(conn, &message) {
            Ok(()) => break,
            Err(NetError::FrameTooLarge(_)) if message.entries.len() > 1 => {
                let retained = message.entries.len().div_ceil(2);
                let _tail_entries = message.entries.split_off(retained);
                let mut tail_pending = pending.split_off(retained);
                tail_pending.append(&mut deferred_tail);
                deferred_tail = tail_pending;
            }
            Err(NetError::FrameTooLarge(size)) => {
                if let Some(update) = pending.first() {
                    let key = (update.entity, update.component);
                    state.mark_oversized(key);
                    tracing::warn!(
                        target: "acacia_net::replication",
                        "quarantined replication value {key:?} after {size}-byte frame rejection"
                    );
                }
                state.requeue_dirty(
                    deferred_tail
                        .iter()
                        .map(|update| (update.entity, update.component)),
                );
                return Ok(());
            }
            Err(error) => {
                state.requeue_dirty(
                    pending
                        .iter()
                        .chain(deferred_tail.iter())
                        .map(|update| (update.entity, update.component)),
                );
                return Err(error);
            }
        }
    }
    state.requeue_dirty(
        deferred_tail
            .iter()
            .map(|update| (update.entity, update.component)),
    );
    for update in pending {
        if update.replace_existing {
            let inserted =
                state.replace_pending(update.entity, update.component, tick, update.bytes);
            debug_assert!(inserted);
        } else {
            let inserted =
                state.insert_pending(update.entity, update.component, tick, update.bytes);
            debug_assert!(inserted);
        }
    }
    Ok(())
}

/// Build the raw bit-encoding of an `Entity` for wire transport.
fn entity_bits(e: acacia_core::Entity) -> u64 {
    ((e.generation() as u64) << 32) | (e.index() as u64)
}

/// Inverse of `entity_bits`.
fn entity_from_bits(raw: u64) -> acacia_core::Entity {
    let index = raw as u32;
    let generation = (raw >> 32) as u32;
    acacia_core::Entity::new(index, generation)
}

fn tick_is_newer(candidate: u32, current: u32) -> bool {
    candidate != 0 && (current == 0 || matches!(cmp_tick(candidate, current), Ordering::Greater))
}

fn tick_is_newest(candidate: u32, current: Option<u32>) -> bool {
    current.is_none_or(|current| matches!(cmp_tick(candidate, current), Ordering::Greater))
}

// ---------------------------------------------------------------------------
// Client-side: NetApply + ack outbound
// ---------------------------------------------------------------------------

/// Apply received `ReplicationMessage`s on the client, advancing the
/// "highest received tick" counter and queuing an outbound ack.
///
/// W6 INTEGRATION NOTE (NetInbox<ReplicationMessage> dual-consumer):
/// This is the **canonical drainer** of `NetInbox<ReplicationMessage>`
/// when `ReplicationPlugin::client` is installed. After applying each
/// message, we re-publish it into [`ReplicationApplied`] so other
/// subscribers (interpolation, prediction bridge) can observe the
/// applied stream without re-draining the inbox. See
/// `replication/applied.rs` for the design rationale (Option (b) from
/// the W4.5 integration prompt).
pub(crate) fn net_apply_client(world: &mut World) {
    if world.get_resource::<ReplicationRegistry>().is_none() {
        return;
    }
    if world
        .get_resource::<NetInbox<ReplicationMessage>>()
        .is_none()
    {
        return;
    }

    // Drain inbox first so we release the borrow before calling per-entry
    // mutators on `world`.
    let messages = world.resource::<NetInbox<ReplicationMessage>>().drain();

    if messages.is_empty() {
        return;
    }

    // W6 INTEGRATION NOTE: stash a clone of each message into the fan-out
    // resource (`ReplicationApplied`) **before** applying. We push before
    // apply so downstream consumers see the same set of messages even if
    // an apply mid-batch fails for a type — they make their own decisions
    // about what to ingest.
    if world
        .get_resource::<crate::replication::applied::ReplicationApplied>()
        .is_some()
    {
        let applied = world.resource_mut::<crate::replication::applied::ReplicationApplied>();
        for inc in &messages {
            applied.push(crate::replication::applied::AppliedMessage {
                from: inc.from,
                channel: inc.channel,
                message: inc.message.clone(),
            });
        }
    }

    // Snapshot the (wire_id -> apply fns) so we don't hold a borrow on the
    // registry while we mutate `world`.
    let apply_table: HashMap<
        crate::replication::wire::ReplicatedTypeId,
        (
            crate::replication::registry::ApplyFullFn,
            crate::replication::registry::ApplyDeltaFn,
            &'static str,
        ),
    > = {
        let reg = world.resource::<ReplicationRegistry>();
        let mut t = HashMap::new();
        for rec in reg.iter() {
            t.insert(
                rec.wire_id,
                (
                    rec.apply_full.clone(),
                    rec.apply_delta.clone(),
                    rec.type_name,
                ),
            );
        }
        t
    };

    let mut highest_tick = None;
    let mut origin = None;

    for inc in messages {
        if tick_is_newest(inc.message.tick, highest_tick) {
            highest_tick = Some(inc.message.tick);
            origin = Some(inc.from);
        }
        for entry in inc.message.entries {
            let wire_id = crate::replication::wire::ReplicatedTypeId(entry.type_id);
            let entity = entity_from_bits(entry.entity);
            let (apply_full, apply_delta, name) = match apply_table.get(&wire_id) {
                Some(v) => v.clone(),
                None => {
                    tracing::warn!(
                        target: "acacia_net::replication",
                        "received entry for unknown wire id 0x{:016x}; dropping",
                        wire_id.raw()
                    );
                    continue;
                }
            };
            let result = if entry.full {
                apply_full(world, entity, &entry.payload)
            } else {
                apply_delta(world, entity, &entry.payload)
            };
            if let Err(e) = result {
                tracing::warn!(
                    target: "acacia_net::replication",
                    "apply {} for {:?}: {}",
                    name,
                    entity,
                    e
                );
            }
        }
    }

    // Track highest tick for ack send.
    if let Some(highest_tick) = highest_tick {
        if let Some(state) = world.get_resource_mut::<crate::replication::acks::ClientAckCursor>() {
            if tick_is_newer(highest_tick, state.last_received_tick) {
                state.last_received_tick = highest_tick;
                state.pending_ack_to = origin;
            }
        }
    }
}

/// Client-side ack sender. Emits one `ReplicationAck` per tick to the
/// connection that fed us the latest snapshot.
pub(crate) fn net_send_acks(world: &mut World) {
    let sender = match world.get_resource::<Sender<ReplicationAck>>() {
        Some(s) => s.clone(),
        None => return,
    };
    let state = match world.get_resource_mut::<ClientAckCursor>() {
        Some(state) => state,
        None => return,
    };
    if let Err(e) = send_pending_ack_with(state, |conn, ack| sender.send(conn, ack)) {
        tracing::warn!(
            target: "acacia_net::replication",
            "ack send failed: {e}"
        );
    }
}

fn send_pending_ack_with<E>(
    state: &mut ClientAckCursor,
    send: impl FnOnce(crate::core::net::ConnectionId, ReplicationAck) -> Result<(), E>,
) -> Result<bool, E> {
    if state.last_received_tick == state.last_acked_tick {
        return Ok(false);
    }
    let Some(conn) = state.pending_ack_to else {
        return Ok(false);
    };
    let tick = state.last_received_tick;
    send(conn, ReplicationAck { tick })?;
    state.last_acked_tick = tick;
    Ok(true)
}

/// Server-side: drain incoming acks, advance per-connection baseline.
pub(crate) fn net_recv_acks(world: &mut World) {
    if world.get_resource::<NetInbox<ReplicationAck>>().is_none() {
        return;
    }
    let incoming = world.resource::<NetInbox<ReplicationAck>>().drain();
    if incoming.is_empty() {
        return;
    }
    let acks = match world.get_resource_mut::<ReplicationAcks>() {
        Some(a) => a,
        None => return,
    };
    for inc in incoming {
        let state = acks.ensure(inc.from);
        state.advance_ack(inc.message.tick);
    }
}

/// Server-side: drop `ReplicationAcks` entries for connections that have
/// disconnected since the last frame.
///
/// Without this, `ConnectionAckState::baselines` and `::pending` would grow
/// indefinitely with entries for dead clients — see the W4.5
/// correctness/integration review (B2).
pub fn net_recv_disconnect(world: &mut World) {
    let to_remove: Vec<crate::core::net::ConnectionId> =
        match world.read_events::<crate::core::net::NetEvent>() {
            Some(events) => events
                .iter()
                .filter_map(|ev| match ev {
                    crate::core::net::NetEvent::Disconnected { conn, .. } => Some(*conn),
                    _ => None,
                })
                .collect(),
            None => Vec::new(),
        };
    if to_remove.is_empty() {
        return;
    }
    if let Some(acks) = world.get_resource_mut::<ReplicationAcks>() {
        for conn in to_remove {
            acks.remove(conn);
        }
    }
}

// ---------------------------------------------------------------------------
// Marker system registration helpers
// ---------------------------------------------------------------------------

/// Register the spec-named "net_sync" system set inside `LateUpdate`. The
/// marker function has no body; it lets regular systems observe the same
/// ordering graph as the exclusive replication systems.
pub(crate) fn register_net_sync_marker(app: &mut acacia_app::App) {
    app.schedule
        .add_system_to_set(Phase::LateUpdate, "net_sync", net_sync_marker);
    app.schedule
        .configure_set_order(Phase::LateUpdate, "net_sync", "net_flush");
}

fn net_sync_marker(_: ResMut<Net>) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replication_tick_freshness_is_wraparound_safe() {
        let before_wrap = u32::MAX - 5;

        assert!(tick_is_newer(1, before_wrap));
        assert!(!tick_is_newer(before_wrap, 1));
        assert!(!tick_is_newer(0, before_wrap));
        assert!(tick_is_newer(before_wrap, 0));
    }

    #[test]
    fn newest_tick_selection_crosses_wraparound() {
        let before_wrap = u32::MAX - 2;
        let mut newest = None;
        for candidate in [before_wrap, u32::MAX, 1] {
            if tick_is_newest(candidate, newest) {
                newest = Some(candidate);
            }
        }

        assert_eq!(newest, Some(1));
    }

    #[test]
    fn persistent_snapshot_replaces_changed_value() {
        let entity = Entity::new(1, 1);
        let component = ComponentTypeId(7);
        let key = (entity, component);
        let mut cache = EncodeFullCache::new();
        cache.insert(
            key,
            CacheEntry {
                bytes: vec![0xaa].into(),
                wire_id: ReplicatedTypeId(9),
            },
        );
        cache.insert(
            key,
            CacheEntry {
                bytes: vec![0xbb].into(),
                wire_id: ReplicatedTypeId(9),
            },
        );

        assert_eq!(cache.len(), 1);
        assert_eq!(cache.by_key.get(&key).unwrap().bytes.as_ref(), [0xbb]);
        assert_eq!(cache.miss_count(), 2);
    }

    #[test]
    fn cache_retains_only_current_component_membership() {
        let retained = (Entity::new(1, 1), ComponentTypeId(7));
        let removed = (Entity::new(2, 1), ComponentTypeId(7));
        let mut cache = EncodeFullCache::new();
        for key in [retained, removed] {
            cache.insert(
                key,
                CacheEntry {
                    bytes: vec![0xaa].into(),
                    wire_id: ReplicatedTypeId(9),
                },
            );
        }

        let evicted = cache.retain_membership(&HashSet::from([retained]));

        assert_eq!(evicted, 1);
        assert!(cache.by_key.contains_key(&retained));
        assert!(!cache.by_key.contains_key(&removed));
    }

    #[test]
    fn outbound_backpressure_does_not_create_pending_state() {
        use crate::core::error::NetError;
        use crate::core::net::ConnectionId;

        let conn = ConnectionId(7);
        let entity = Entity::new(1, 1);
        let component = ComponentTypeId(9);
        let key = (entity, component);
        let mut state = ConnectionAckState::new();
        state.initialize_membership([key]);
        let message = ReplicationMessage {
            tick: 11,
            entries: vec![DeltaEntry {
                entity: entity_bits(entity),
                type_id: 3,
                full: false,
                payload: vec![1],
            }],
        };

        let failed = send_outbound_with(
            &mut state,
            conn,
            message.clone(),
            vec![PendingUpdate {
                entity,
                component,
                bytes: vec![2].into(),
                replace_existing: false,
            }],
            |_conn, _message| Err(NetError::Backpressure),
        );

        assert!(matches!(failed, Err(NetError::Backpressure)));
        assert!(state.pending.is_empty());
        assert_eq!(state.dirty_keys().collect::<Vec<_>>(), vec![key]);

        let retried = send_outbound_with(
            &mut state,
            conn,
            message,
            vec![PendingUpdate {
                entity,
                component,
                bytes: vec![2].into(),
                replace_existing: false,
            }],
            |sent_to, sent| {
                assert_eq!(sent_to, conn);
                assert_eq!(sent.tick, 11);
                Ok::<(), NetError>(())
            },
        );

        assert!(retried.is_ok());
        let pending = &state.pending[&(entity, component)];
        assert_eq!(pending.tick, 11);
        assert_eq!(pending.snapshot.as_ref(), [2]);
    }

    #[test]
    fn oversized_batch_splits_once_and_requeues_the_tail() {
        use crate::core::net::ConnectionId;

        let conn = ConnectionId(7);
        let component = ComponentTypeId(9);
        let keys: Vec<_> = (0..4)
            .map(|index| (Entity::new(index, 1), component))
            .collect();
        let mut state = ConnectionAckState::new();
        state.initialize_membership(keys.iter().copied());
        assert_eq!(state.take_dirty_keys(4), keys);
        let message = ReplicationMessage {
            tick: 11,
            entries: keys
                .iter()
                .map(|(entity, _component)| DeltaEntry {
                    entity: entity_bits(*entity),
                    type_id: 3,
                    full: true,
                    payload: vec![1],
                })
                .collect(),
        };
        let pending = keys
            .iter()
            .map(|(entity, component)| PendingUpdate {
                entity: *entity,
                component: *component,
                bytes: vec![2].into(),
                replace_existing: false,
            })
            .collect();
        let mut attempts = Vec::new();

        send_outbound_with(&mut state, conn, message, pending, |_conn, message| {
            attempts.push(message.entries.len());
            if message.entries.len() > 2 {
                Err(NetError::FrameTooLarge(message.encoded_frame_len()))
            } else {
                Ok(())
            }
        })
        .unwrap();

        assert_eq!(attempts, vec![4, 2]);
        assert_eq!(state.pending.len(), 2);
        assert!(state.pending.contains_key(&keys[0]));
        assert!(state.pending.contains_key(&keys[1]));
        assert_eq!(state.take_dirty_keys(4), keys[2..]);
        state.advance_ack(11);
        assert_eq!(state.baselines.len(), 2);
        assert!(!state.baselines.contains_key(&keys[2]));
    }

    #[test]
    fn backpressure_after_split_requeues_the_whole_batch_in_order() {
        use crate::core::net::ConnectionId;

        let conn = ConnectionId(7);
        let component = ComponentTypeId(9);
        let keys: Vec<_> = (0..4)
            .map(|index| (Entity::new(index, 1), component))
            .collect();
        let mut state = ConnectionAckState::new();
        state.initialize_membership(keys.iter().copied());
        state.take_dirty_keys(4);
        let message = ReplicationMessage {
            tick: 11,
            entries: keys
                .iter()
                .map(|(entity, _component)| DeltaEntry {
                    entity: entity_bits(*entity),
                    type_id: 3,
                    full: true,
                    payload: vec![1],
                })
                .collect(),
        };
        let pending = keys
            .iter()
            .map(|(entity, component)| PendingUpdate {
                entity: *entity,
                component: *component,
                bytes: vec![2].into(),
                replace_existing: false,
            })
            .collect();

        let result = send_outbound_with(&mut state, conn, message, pending, |_conn, message| {
            if message.entries.len() > 2 {
                Err(NetError::FrameTooLarge(message.encoded_frame_len()))
            } else {
                Err(NetError::Backpressure)
            }
        });

        assert!(matches!(result, Err(NetError::Backpressure)));
        assert!(state.pending.is_empty());
        assert_eq!(state.take_dirty_keys(4), keys);
    }

    #[test]
    fn singleton_oversize_is_quarantined_until_the_value_changes() {
        use crate::core::net::ConnectionId;

        let conn = ConnectionId(7);
        let key = (Entity::new(1, 1), ComponentTypeId(9));
        let mut state = ConnectionAckState::new();
        state.initialize_membership([key]);
        state.take_dirty_keys(1);
        let message = ReplicationMessage {
            tick: 11,
            entries: vec![DeltaEntry {
                entity: entity_bits(key.0),
                type_id: 3,
                full: true,
                payload: vec![1],
            }],
        };
        let pending = vec![PendingUpdate {
            entity: key.0,
            component: key.1,
            bytes: vec![2].into(),
            replace_existing: false,
        }];

        send_outbound_with(&mut state, conn, message, pending, |_conn, message| {
            Err(NetError::FrameTooLarge(message.encoded_frame_len()))
        })
        .unwrap();

        assert!(state.is_oversized(key));
        assert!(state.pending.is_empty());
        assert!(state.take_dirty_keys(1).is_empty());

        state.mark_dirty(key);
        assert!(!state.is_oversized(key));
        assert_eq!(state.take_dirty_keys(1), vec![key]);
        state.mark_oversized(key);
        state.remove_membership(key);
        assert_eq!(state.oversized_len(), 0);
    }

    #[test]
    fn ack_backpressure_keeps_the_ack_retryable() {
        use crate::core::error::NetError;
        use crate::core::net::ConnectionId;

        let conn = ConnectionId(9);
        let mut state = ClientAckCursor {
            last_received_tick: 17,
            last_acked_tick: 12,
            pending_ack_to: Some(conn),
        };

        let failed = send_pending_ack_with(&mut state, |_conn, _ack| Err(NetError::Backpressure));

        assert!(matches!(failed, Err(NetError::Backpressure)));
        assert_eq!(state.last_acked_tick, 12);

        let retried = send_pending_ack_with(&mut state, |sent_to, ack| {
            assert_eq!(sent_to, conn);
            assert_eq!(ack.tick, 17);
            Ok::<(), NetError>(())
        });

        assert!(matches!(retried, Ok(true)));
        assert_eq!(state.last_acked_tick, 17);
    }
}
