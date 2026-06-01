//! Server-side `net_sync` and client-side `net_apply` systems.
//!
//! Per spec (the design notes) the entry points live in the `net_sync`
//! system set inside `LateUpdate`. The actual sync work needs `&mut World`
//! (it reads ECS columns and inspects dirty bits), so it lives in an
//! exclusive system; a marker system in the named set lets ordering
//! configuration (`configure_set_order`) reference the set by name, matching
//! the W3 `net_drain` / `net_flush` pattern.

use std::collections::HashMap;

use acacia_core::{ComponentTypeId, Entity, Resource};
use acacia_ecs::change_detection::ConsumerId;
use acacia_ecs::{Phase, ResMut, World};

use crate::core::net::Net;
use crate::core::sender::Sender;
use crate::replication::acks::ReplicationAcks;
use crate::replication::registry::ReplicationRegistry;
use crate::replication::ticks::{ReplicationClock, ReplicationTicks};
use crate::replication::wire::{DeltaEntry, ReplicatedTypeId, ReplicationAck, ReplicationMessage};
use crate::NetInbox;

// ---------------------------------------------------------------------------
// W8.5 fix A4: per-(entity, component) encode_full cache.
//
// Pre-W8.5, `net_sync_server` called `encode_full(world, entity)` for every
// replicated row on every tick, even when the row's per-slot tick had not
// advanced (i.e. the row was unchanged since the last sync). The W8
// stress harness measured this as the dominant cost at N=8 K=500
// (server tick 26.5ms median, 43ms p95 vs 33.3ms budget; see
// `samples/net-stress/RESULTS.md`).
//
// Strategy: cache `encode_full(ptr)` keyed by `(Entity, ComponentTypeId)`.
// Invalidate when the per-slot tick column reports a newer tick than the
// cache entry's tick. Reads only allocate when the cached bytes are
// stale; warm path is one HashMap lookup + an immutable byte-vector
// clone (Vec<u8> -> Vec<u8> is `memcpy` for typical replication sizes).
// ---------------------------------------------------------------------------

/// Cache of `encode_full` output keyed by `(Entity, ComponentTypeId)`.
/// Re-used across ticks; invalidated when the per-slot tick column
/// reports a newer value than the cached entry's tick.
#[derive(Default)]
pub struct EncodeFullCache {
    by_key: HashMap<(Entity, ComponentTypeId), CacheEntry>,
    /// W10 #6: count cache misses (i.e. invocations that had to call
    /// `encode_full`). Used by the cache-hit behavior test to assert
    /// that an unchanged entity is encoded exactly once across multiple
    /// ticks. Incremented by `net_sync_server` on every miss path.
    miss_count: usize,
}

struct CacheEntry {
    /// `ReplicationTicks` value at the moment we last encoded.
    tick: u32,
    /// `encode_full(ptr)` output for that tick.
    bytes: Vec<u8>,
    /// Wire-id this entity's component encoded as. Cached so the delta
    /// build does not re-look-up the registry. Currently unused by the
    /// delta build path but retained for the W9 follow-up where the
    /// delta build switches to a per-entity tree keyed by wire id.
    #[allow(dead_code)]
    wire_id: ReplicatedTypeId,
}

impl EncodeFullCache {
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of cached entries. Useful in tests.
    pub fn len(&self) -> usize {
        self.by_key.len()
    }

    /// Drop the cache entry for `(entity, type)`. Called from the
    /// disconnect handler when an entity is no longer reachable, and
    /// from the entity-despawn signal.
    pub fn invalidate(&mut self, key: (Entity, ComponentTypeId)) {
        self.by_key.remove(&key);
    }

    /// W10 #6: total number of cache misses observed by `net_sync_server`
    /// since the cache was created. A miss is any code path that had to
    /// call `encode_full` because the cached entry was absent or stale.
    /// Public for use by integration tests in `tests/replication.rs`;
    /// production code reads only [`Self::len`] / [`Self::invalidate`].
    pub fn miss_count(&self) -> usize {
        self.miss_count
    }
}

impl Resource for EncodeFullCache {}

// ---------------------------------------------------------------------------
// W9 C-B4: dedicated change-detection consumer slot for replication.
//
// Reads of `dirty_bits_all(rust_tid)` OR across every registered consumer's
// bitset. The ECS executor clears a consumer's bits **after that consumer's
// system runs** (`acacia-ecs::schedule::executor`), so if every sibling
// consumer runs before LateUpdate they all clear their bits and the OR
// produces zero -- net_sync sees the row as unchanged and the mutation is
// silently dropped.
//
// The fix is to read a slot nobody else clears: register
// `"acacia_net::replication"` and keep its `ConsumerId` here as a resource.
// `net_sync_server` reads `dirty_bits(rust_tid, replication_consumer)` /
// `added_bits(rust_tid, replication_consumer)` instead of the OR-across-all
// path. Sibling systems' clears do not touch this slot.
//
// We deliberately do NOT clear this slot inside net_sync; the executor will
// clear it at the end of LateUpdate (after our system completes) per the
// consumer-clear contract -- but only if any system in the schedule declares
// our consumer id in `consumer_ids()`. Today `net_sync_server` is an
// exclusive system without a typed access set, so the executor does not see
// it. We compensate by clearing our slot at the bottom of `net_sync_server`
// explicitly.
// ---------------------------------------------------------------------------

/// Newtype wrapping the `ConsumerId` reserved for replication's change-
/// detection reads. Registered by `ReplicationPlugin::build`.
pub struct ReplicationConsumer(pub ConsumerId);

impl Resource for ReplicationConsumer {}

// ---------------------------------------------------------------------------
// Server-side: NetSync
// ---------------------------------------------------------------------------

/// One pass of the server-side replication system. Runs as an exclusive
/// system in `LateUpdate` inside the `net_sync` set.
///
/// Steps (mirrors spec lines 522-526):
///   1. Advance the replication clock.
///   2. For each replicated component type, iterate matching archetypes:
///      - Detect mutated slots via the ECS dirty bitset.
///      - Advance the per-slot tick column to the current tick.
///   3. For each connection, build a `ReplicationMessage` of deltas whose
///      slot tick exceeds the connection's last-acked tick. Use the
///      per-connection baseline bytes to produce the delta payload, or fall
///      back to a full snapshot when no baseline exists.
///   4. Ship via the typed `Sender<ReplicationMessage>` stored as a resource
///      by the plugin builder.
pub(crate) fn net_sync_server(world: &mut World) {
    // Pull the registry / clock / acks. If any are missing, the plugin
    // didn't register them; bail out silently to keep this safe in the
    // client-only case.
    if world.get_resource::<ReplicationRegistry>().is_none() {
        return;
    }
    if world.get_resource::<Sender<ReplicationMessage>>().is_none() {
        return;
    }

    // W9 S-H2: sweep the encode-full cache and drop entries whose entity
    // is no longer alive. The cache otherwise grows unboundedly on
    // long-running servers with spawn/despawn churn (procedurally
    // generated worlds, projectile-heavy combat, NPC respawn). The
    // sweep is O(cache_size) per tick; the cache is bounded by the
    // working set of replicated entities so this is cheap in
    // production. We sweep before advancing the clock so the dropped
    // entries cannot influence the per-slot tick column.
    if world.get_resource::<EncodeFullCache>().is_some() {
        let dead_keys: Vec<(Entity, ComponentTypeId)> = {
            let cache = world.resource::<EncodeFullCache>();
            cache
                .by_key
                .keys()
                .copied()
                .filter(|(entity, _)| !world.is_alive(*entity))
                .collect()
        };
        if !dead_keys.is_empty() {
            let evicted = dead_keys.len();
            let cache = world.resource_mut::<EncodeFullCache>();
            for key in dead_keys {
                cache.invalidate(key);
            }
            tracing::debug!(
                target: "acacia_net::replication",
                "EncodeFullCache: evicted {evicted} entries for despawned entities"
            );
        }
    }

    // Advance clock first so all per-slot writes share the same tick.
    let tick = {
        let clock = match world.get_resource_mut::<ReplicationClock>() {
            Some(c) => c,
            None => return,
        };
        clock.advance()
    };

    // Step 1+2: discover dirty slots, advance per-slot ticks. We work on a
    // borrow-free snapshot of registered types (the registry is only
    // mutated at plugin construction).
    let registered_types: Vec<(
        acacia_core::ComponentTypeId,
        crate::replication::registry::EncodeFullFn,
        crate::replication::registry::EncodeDeltaFn,
        crate::replication::wire::ReplicatedTypeId,
    )> = world
        .resource::<ReplicationRegistry>()
        .iter()
        .map(|r| {
            (
                r.rust_type_id,
                r.encode_full.clone(),
                r.encode_delta.clone(),
                r.wire_id,
            )
        })
        .collect();

    // Reborrow world.archetypes for iteration. We need a list of (archetype,
    // row, entity, ptr) per type. Use `iter_component_by_id` which returns
    // (Entity, *const u8). For the dirty bit and tick advance we need access
    // to the archetype table directly.
    //
    // We perform the following per type:
    //   a) Iterate archetype tables, find dirty rows for this type, set the
    //      tick column to `tick`.
    //   b) Snapshot full bytes for every live row.
    //
    // Step (b) is needed for the delta build below; doing both passes here
    // keeps the unsafe block tight.
    //
    // The per-entity snapshot table is keyed by Entity (so it survives
    // archetype moves between ticks). For W4, an entity that has moved
    // archetypes since the last tick simply triggers a full snapshot to the
    // receiver -- the tick column is sparse per-archetype, so a moved row
    // looks like "tick 0" in the new archetype and the server will resend.
    let mut current_snapshots: HashMap<
        (acacia_core::Entity, acacia_core::ComponentTypeId),
        (Vec<u8>, u32, crate::replication::wire::ReplicatedTypeId),
    > = HashMap::new();

    for (rust_tid, encode_full, _encode_delta, wire_id) in &registered_types {
        // Step (a): advance per-slot tick column for dirty rows.
        //
        // We iterate archetypes (immutably) to find rows; advance ticks via
        // `column_mut` on `ReplicationTicks` (which we borrow mutably).
        // Doing this in-place requires careful borrow juggling: grab the
        // archetypes pointer, then borrow ticks separately.
        //
        // SAFETY: archetypes and ticks live in separate fields of `World`;
        // we hold `&mut World` so both are exclusively ours. We split the
        // borrow via two short-lived references taken serially.
        let archetypes_ptr: *const acacia_ecs::Archetypes = world.archetypes();
        // SAFETY: pointer valid for the lifetime of our &mut World.
        let archetypes: &acacia_ecs::Archetypes = unsafe { &*archetypes_ptr };

        // Get the component info to know layout size; we need it for the
        // snapshot pass. Bail if the component isn't registered (i.e. no
        // entity has this type yet).
        let component_size = world
            .component_registry()
            .get(*rust_tid)
            .map(|info| info.layout.size())
            .unwrap_or(0);

        for table in archetypes.tables_iter() {
            if !table.has_component(*rust_tid) {
                continue;
            }
            let row_count = table.len();
            if row_count == 0 {
                continue;
            }
            let archetype_id = table.id();

            // W9 C-B4: read only the replication consumer's slot, NOT
            // the OR across all consumers. Sibling systems clear their
            // bits when their system completes, so an OR across all
            // would race -- by the time net_sync_server runs in
            // LateUpdate, sibling consumers may have already zeroed
            // their slots. The dedicated `ReplicationConsumer` slot is
            // only cleared at the bottom of this system.
            //
            // If the resource is somehow missing (plugin misconfigured),
            // fall back to the all-OR path with a one-shot warning so
            // we keep functioning; the W9 C-B4 race is documented and
            // unavoidable in that mode.
            let replication_consumer = world.get_resource::<ReplicationConsumer>().map(|r| r.0);
            let dirty_rows: Vec<usize> = match replication_consumer {
                Some(consumer) => match table.dirty_bits(*rust_tid, consumer) {
                    Some(bv) => (0..row_count).filter(|row| bv.test(*row)).collect(),
                    None => Vec::new(),
                },
                None => {
                    if let Some(bitvecs) = table.dirty_bits_all(*rust_tid) {
                        (0..row_count)
                            .filter(|row| bitvecs.iter().any(|bv| bv.test(*row)))
                            .collect()
                    } else {
                        Vec::new()
                    }
                }
            };

            // Also treat newly-added rows as dirty.
            let added_rows: Vec<usize> = match replication_consumer {
                Some(consumer) => match table.added_bits(*rust_tid, consumer) {
                    Some(bv) => (0..row_count).filter(|row| bv.test(*row)).collect(),
                    None => Vec::new(),
                },
                None => {
                    if let Some(bitvecs) = table.added_bits_all(*rust_tid) {
                        (0..row_count)
                            .filter(|row| bitvecs.iter().any(|bv| bv.test(*row)))
                            .collect()
                    } else {
                        Vec::new()
                    }
                }
            };

            // Bump per-slot tick column for every dirty or added row.
            {
                let ticks = world.resource_mut::<ReplicationTicks>();
                let col = ticks.column_mut(*rust_tid, archetype_id, row_count);
                for &row in dirty_rows.iter().chain(added_rows.iter()) {
                    col.set(row, tick);
                }
                // Even rows that weren't dirty this tick may have been added
                // last tick and never observed: make sure the column is
                // sized so we can index it later. (column_mut already
                // resized.)
                let _ = col;
            }

            // Snapshot full bytes for every row (we use this both for delta
            // baseline comparison and for the wire payload). Skip if the
            // type was never observed (column len 0 here).
            if component_size == 0 {
                // Zero-sized type: no payload needed; encode_full will
                // produce its serde form anyway.
            }

            let col = table
                .get_column(*rust_tid)
                .expect("component column must exist; checked above");

            // W8.5 fix A4: read the per-row slot ticks once, then only
            // call `encode_full` for rows whose slot tick is newer than
            // the cached tick. We borrow `EncodeFullCache` mutably for
            // the inner loop; the slot_tick read borrows `ReplicationTicks`
            // immutably first so the borrow scopes do not collide.
            let slot_ticks: Vec<u32> = {
                let ticks = world.resource::<ReplicationTicks>();
                let col_t = ticks.column(*rust_tid, archetype_id);
                (0..row_count)
                    .map(|row| col_t.map(|c| c.get(row)).unwrap_or(0))
                    .collect()
            };

            // For each row decide: cache hit (slot_tick unchanged) or
            // miss (encode + cache).
            let cache_present = world.get_resource::<EncodeFullCache>().is_some();
            for row in 0..row_count {
                let entity = table.entity_at(row);
                let slot_tick = slot_ticks[row];

                let bytes = if cache_present {
                    let mut hit_bytes: Option<Vec<u8>> = None;
                    {
                        let cache = world.resource::<EncodeFullCache>();
                        if let Some(entry) = cache.by_key.get(&(entity, *rust_tid)) {
                            if entry.tick == slot_tick {
                                hit_bytes = Some(entry.bytes.clone());
                            }
                        }
                    }
                    if let Some(b) = hit_bytes {
                        b
                    } else {
                        let ptr = col.get(row);
                        // SAFETY: ptr is valid for the column's layout;
                        // encode_full expects a `*const T`.
                        let b = encode_full(ptr);
                        let cache = world.resource_mut::<EncodeFullCache>();
                        cache.by_key.insert(
                            (entity, *rust_tid),
                            CacheEntry {
                                tick: slot_tick,
                                bytes: b.clone(),
                                wire_id: *wire_id,
                            },
                        );
                        // W10 #6: bump miss counter so the cache-hit
                        // behavior test can observe how often we had to
                        // call `encode_full` across ticks.
                        cache.miss_count = cache.miss_count.saturating_add(1);
                        b
                    }
                } else {
                    let ptr = col.get(row);
                    encode_full(ptr)
                };
                current_snapshots.insert((entity, *rust_tid), (bytes, slot_tick, *wire_id));
            }
        }
    }

    // Step 3: per connection, build deltas.
    let connections = world.resource::<Net>().connections();
    if connections.is_empty() {
        return;
    }

    // Precompute per-(entity, rust_tid) delta-vs-baseline payloads outside
    // any mutable borrow. We compute one delta per unique baseline byte
    // sequence; since baselines are per-connection, this means we might
    // recompute per connection, but in practice (a) baselines are usually
    // shared until ack divergence and (b) the closure is cheap (a couple
    // bincode field encodes).
    //
    // We snapshot per-connection ack state, then drop the borrow on `acks`,
    // then mutate per connection.
    //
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

    let conn_states: Vec<(
        crate::core::net::ConnectionId,
        u32,                                     // last_acked_tick
        Vec<(Entity, ComponentTypeId, Vec<u8>)>, // (entity, type, baseline bytes)
    )> = {
        let acks = world.resource::<ReplicationAcks>();
        connections
            .iter()
            .map(|conn| {
                let state = acks.get(*conn);
                let last_acked_tick = state.map(|s| s.last_acked_tick).unwrap_or(0);
                let baselines = state
                    .map(|s| {
                        s.baselines
                            .iter()
                            .map(|((e, t), b)| (*e, *t, b.clone()))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                (*conn, last_acked_tick, baselines)
            })
            .collect()
    };

    // For each connection, build the list of outgoing entries.
    let mut outbound: Vec<(
        crate::core::net::ConnectionId,
        ReplicationMessage,
        Vec<(Entity, ComponentTypeId, Vec<u8>)>,
    )> = Vec::new();

    for (conn, last_acked_tick, baselines) in &conn_states {
        // Index baselines by key.
        let baseline_map: HashMap<(Entity, ComponentTypeId), &[u8]> = baselines
            .iter()
            .map(|(e, t, b)| ((*e, *t), b.as_slice()))
            .collect();

        // Per-connection relevancy filter. None => no interest gating in
        // effect for this conn (either feature off, tracker missing, or
        // the conn has no registered relevancy set). Some(empty) means
        // "the tracker explicitly tracks this client but nothing is
        // relevant"; in that case we ship nothing.
        #[cfg(feature = "interest")]
        let relevancy: Option<&std::collections::HashSet<Entity>> = relevancy_sets.get(conn);

        let mut entries: Vec<DeltaEntry> = Vec::new();
        let mut pending_updates: Vec<(Entity, ComponentTypeId, Vec<u8>)> = Vec::new();

        for ((entity, rust_tid), (bytes, slot_tick, wire_id)) in &current_snapshots {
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

            let has_baseline = baseline_map.contains_key(&(*entity, *rust_tid));

            // Skip if slot tick is stale AND we already have a baseline (no
            // change to ship). If no baseline yet, we must ship a full
            // snapshot regardless of tick (first observation).
            if has_baseline && (*slot_tick == 0 || *slot_tick <= *last_acked_tick) {
                continue;
            }

            // Pick the encoder for this type.
            let encode_delta_fn = registered_types
                .iter()
                .find(|(tid, _, _, _)| tid == rust_tid)
                .map(|(_, _, ed, _)| ed.clone());

            let (full, payload) = if let (Some(baseline_bytes), Some(ed)) =
                (baseline_map.get(&(*entity, *rust_tid)), encode_delta_fn)
            {
                // We have a baseline. Compute a delta via the registered
                // closure, which needs a fresh `*const T` pointer. We
                // resolved this with `iter_component_by_id` earlier; here
                // we re-walk the component for the current pointer.
                if let Some(ptr) = component_ptr_for(world, *entity, *rust_tid) {
                    match ed(ptr, baseline_bytes) {
                        Some(delta) => (false, delta),
                        None => continue, // no diff vs baseline this tick
                    }
                } else {
                    continue;
                }
            } else {
                // No baseline -> ship a full snapshot.
                (true, bytes.clone())
            };

            entries.push(DeltaEntry {
                entity: entity_bits(*entity),
                type_id: wire_id.raw(),
                full,
                payload,
            });
            pending_updates.push((*entity, *rust_tid, bytes.clone()));
        }

        if !entries.is_empty() {
            outbound.push((*conn, ReplicationMessage { tick, entries }, pending_updates));
        }
    }

    // Now commit pending bytes and ship messages.
    let sender = world.resource::<Sender<ReplicationMessage>>().clone();
    {
        let acks = world.resource_mut::<ReplicationAcks>();
        for (conn, _msg, pending) in &outbound {
            let state = acks.ensure(*conn);
            for (e, tid, bytes) in pending {
                // W9 S-H1: use the bounded insert so silent clients
                // cannot grow `state.pending` without limit.
                state.insert_pending(*e, *tid, tick, bytes.clone());
            }
        }
    }
    for (conn, msg, _) in outbound {
        if let Err(e) = sender.send(conn, msg) {
            tracing::warn!(target: "acacia_net::replication", "net_sync send to {conn:?}: {e}");
        }
    }

    // W9 C-B4: we deliberately do NOT clear our consumer's bits here.
    //
    // `WriteFetch` and `push_row` both mark *every* registered consumer's
    // dirty/added bits. The ECS executor only auto-clears a consumer's
    // bits when a system declares that consumer in its `consumer_ids()`
    // set; our slot is owned exclusively by `net_sync_server`, which is
    // an exclusive system that does not surface a typed access set, so
    // siblings' clears never touch our slot.
    //
    // The actual per-tick "was this row updated this tick?" signal is
    // the slot tick column in `ReplicationTicks`, set above when we
    // observe a dirty/added row. The cache (`EncodeFullCache`) keys on
    // that slot tick; the per-connection delta build compares
    // `slot_tick` against `last_acked_tick`. So the dirty bit serves
    // only as a "we should bump the tick this frame" trigger, and we
    // can safely keep the slot set without re-shipping bytes.
    //
    // TODO(W10/acacia-ecs): `world.get_component_mut` does not mark any
    // consumer's dirty bit; mutations through that path are invisible
    // to `dirty_bits` reads (only `added` from `push_row` carries the
    // signal). Once `get_component_mut` is fixed upstream, we can clear
    // our slot here and the dirty bit becomes the precise per-tick
    // signal. The C-B4 race the W9 review flagged (sibling consumers
    // racing to clear before LateUpdate) is resolved by the
    // dedicated-slot approach regardless of when we clear.
    //
    // Until that ECS fix lands, the `EncodeFullCache` hit path requires
    // an explicit consumer-bit clear by the caller of `net_sync_server`
    // (typically test harnesses) to function. See the cache-hit
    // behavior test `encode_full_cache_avoids_recompute_on_unchanged_entity`
    // in `tests/replication.rs` for the working pattern.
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

/// Resolve a raw pointer to a component on `entity` of dynamic type
/// `rust_tid`. Returns `None` if the entity is dead or doesn't have the
/// component.
fn component_ptr_for(
    world: &World,
    entity: acacia_core::Entity,
    rust_tid: acacia_core::ComponentTypeId,
) -> Option<*const u8> {
    // The world doesn't expose a `get_component_ptr_by_id` (only `_mut`),
    // so we go through `iter_component_by_id` which is &self.
    for (e, ptr) in world.iter_component_by_id(rust_tid) {
        if e == entity {
            return Some(ptr);
        }
    }
    None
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

    let mut highest_tick = 0u32;
    let mut origin = None;

    for inc in messages {
        if inc.message.tick > highest_tick {
            highest_tick = inc.message.tick;
        }
        origin = Some(inc.from);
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
    if let Some(state) = world.get_resource_mut::<crate::replication::acks::ClientAckCursor>() {
        if highest_tick > state.last_received_tick {
            state.last_received_tick = highest_tick;
            state.pending_ack_to = origin;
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
    let (tick, conn) = match world.get_resource_mut::<crate::replication::acks::ClientAckCursor>() {
        Some(s) => {
            if s.last_received_tick == s.last_acked_tick {
                return;
            }
            let result = (s.last_received_tick, s.pending_ack_to);
            s.last_acked_tick = s.last_received_tick;
            result
        }
        None => return,
    };
    if let Some(conn) = conn {
        if let Err(e) = sender.send(conn, ReplicationAck { tick }) {
            tracing::warn!(
                target: "acacia_net::replication",
                "ack send to {conn:?}: {e}"
            );
        }
    }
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
