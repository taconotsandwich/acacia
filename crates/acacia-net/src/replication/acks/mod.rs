//! Per-connection acknowledgement tracking and baseline storage.
//!
//! For each connection the server keeps:
//! - `last_acked_tick`: the highest tick the client has acknowledged.
//! - `baselines`: per (entity, replicated type) the last full snapshot bytes
//!   the client is known to hold. Used to (a) compute deltas relative to the
//!   client's current state and (b) regenerate a full snapshot on
//!   reconnection / ack loss.
//! - `dirty`: membership keys that still need comparison or acknowledgement.
//!
//! Baseline storage is per-connection because two clients may have acked
//! different ticks; sending the same wire delta to both would corrupt the
//! laggard. The per-connection baseline is the only correct source for
//! "what does this client think `Health` looks like right now".

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

use acacia_core::{ComponentTypeId, Entity, Resource};

use crate::core::net::ConnectionId;

/// Wraparound-safe comparison for replication tick `u32`s.
///
/// Mirrors the trick `prediction/seq.rs` uses for `InputSeq`: treats the
/// difference between two ticks as a *signed* `i32`. As long as the two
/// ticks are within `i32::MAX` of each other in the monotonic order, the
/// comparison is correct across `u32::MAX -> 0` wraparound. The
/// `ReplicationClock` explicitly wraps (see `replication/ticks.rs`), so
/// naive `<=` on raw `u32`s would discard a post-wrap ack of `1` against a
/// `last_acked_tick` of `u32::MAX - 5`.
pub(crate) fn cmp_tick(a: u32, b: u32) -> Ordering {
    let delta = a.wrapping_sub(b) as i32;
    match delta {
        0 => Ordering::Equal,
        d if d > 0 => Ordering::Greater,
        _ => Ordering::Less,
    }
}

/// W9 S-H1: cap the per-connection `pending` deque to bound memory growth
/// against a client that never acks. At 60Hz with K=500 entities and one
/// component at ~256 bytes baseline, an unbounded pending map would grow
/// ~7.5MB/sec per silent connection (see W9 Security review H2).
///
/// New entries are deferred when either the entry or byte budget is full;
/// acknowledged history is never evicted to admit newer work.
pub(crate) const MAX_PENDING_PER_CONN: usize = 256;
pub(crate) const MAX_PENDING_BYTES_PER_CONN: usize = crate::core::codec::MAX_FRAME_BYTES;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingRecord {
    pub tick: u32,
    pub snapshot: Arc<[u8]>,
}

/// State the server tracks per connected client.
pub struct ConnectionAckState {
    /// Highest tick the client has acked. `0` means "no ack yet" -- the next
    /// outgoing message must be a full snapshot.
    pub last_acked_tick: u32,
    /// Per-(entity, component) baseline bytes. Keyed by Rust
    /// `ComponentTypeId` so the server can resolve the encoder. Bytes are
    /// the full bincode-serialised form (output of `encode_full`).
    pub baselines: HashMap<(Entity, ComponentTypeId), Arc<[u8]>>,
    /// Latest per-(entity, component) snapshot sent but not yet acked. Once
    /// `last_acked_tick >= record.tick`, it is promoted into `baselines`.
    ///
    /// Storing the unacked bytes gives ack promotion the exact snapshot that
    /// the client applied before the next delta is encoded.
    ///
    /// Bounded by both entry count and snapshot bytes.
    pending: HashMap<(Entity, ComponentTypeId), PendingRecord>,
    pending_snapshot_bytes: usize,
    max_pending_entries: usize,
    max_pending_snapshot_bytes: usize,
    hot_dirty: HashSet<(Entity, ComponentTypeId)>,
    hot_order: VecDeque<(Entity, ComponentTypeId)>,
    cold_dirty: HashSet<(Entity, ComponentTypeId)>,
    cold_order: VecDeque<(Entity, ComponentTypeId)>,
    dirty_during_flight: HashSet<(Entity, ComponentTypeId)>,
    oversized: HashSet<(Entity, ComponentTypeId)>,
    heartbeat_due_tick: Option<u32>,
    prefer_hot: bool,
    membership_initialized: bool,
    #[cfg(feature = "interest")]
    relevant_entities: Option<HashSet<Entity>>,
}

impl Default for ConnectionAckState {
    fn default() -> Self {
        Self {
            last_acked_tick: 0,
            baselines: HashMap::new(),
            pending: HashMap::new(),
            pending_snapshot_bytes: 0,
            max_pending_entries: MAX_PENDING_PER_CONN,
            max_pending_snapshot_bytes: MAX_PENDING_BYTES_PER_CONN,
            hot_dirty: HashSet::new(),
            hot_order: VecDeque::new(),
            cold_dirty: HashSet::new(),
            cold_order: VecDeque::new(),
            dirty_during_flight: HashSet::new(),
            oversized: HashSet::new(),
            heartbeat_due_tick: None,
            prefer_hot: true,
            membership_initialized: false,
            #[cfg(feature = "interest")]
            relevant_entities: None,
        }
    }
}

impl ConnectionAckState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns `false` without mutating existing history when admission
    /// would exceed the configured count or byte bound.
    pub fn insert_pending(
        &mut self,
        entity: Entity,
        component: ComponentTypeId,
        tick: u32,
        bytes: impl Into<Arc<[u8]>>,
    ) -> bool {
        self.insert_pending_record((entity, component), tick, bytes.into())
    }

    fn insert_pending_record(
        &mut self,
        key: (Entity, ComponentTypeId),
        tick: u32,
        snapshot: Arc<[u8]>,
    ) -> bool {
        if !self.can_admit_pending(key, snapshot.len()) {
            return false;
        }
        if let Some(previous) = self.pending.remove(&key) {
            self.pending_snapshot_bytes = self
                .pending_snapshot_bytes
                .saturating_sub(previous.snapshot.len());
        }
        self.pending_snapshot_bytes = self.pending_snapshot_bytes.saturating_add(snapshot.len());
        self.pending.insert(key, PendingRecord { tick, snapshot });
        self.hot_dirty.remove(&key);
        self.cold_dirty.remove(&key);
        self.debug_assert_pending_accounting();
        true
    }

    pub(crate) fn configure_pending_limits(&mut self, max_entries: usize, max_bytes: usize) {
        self.max_pending_entries = max_entries;
        self.max_pending_snapshot_bytes = max_bytes;
    }

    pub(crate) fn can_admit_pending(
        &self,
        key: (Entity, ComponentTypeId),
        snapshot_bytes: usize,
    ) -> bool {
        let previous_bytes = self
            .pending
            .get(&key)
            .map_or(0, |record| record.snapshot.len());
        let entry_count = self.pending.len() + usize::from(!self.pending.contains_key(&key));
        let byte_count = self
            .pending_snapshot_bytes
            .saturating_sub(previous_bytes)
            .saturating_add(snapshot_bytes);
        entry_count <= self.max_pending_entries && byte_count <= self.max_pending_snapshot_bytes
    }

    pub(crate) fn initialize_membership(
        &mut self,
        membership: impl IntoIterator<Item = (Entity, ComponentTypeId)>,
    ) {
        if self.membership_initialized {
            return;
        }
        self.requeue_cold(membership);
        self.membership_initialized = true;
    }

    pub(crate) fn membership_initialized(&self) -> bool {
        self.membership_initialized
    }

    pub(crate) fn mark_dirty(&mut self, key: (Entity, ComponentTypeId)) {
        if self.membership_initialized {
            self.oversized.remove(&key);
            if self.pending.contains_key(&key) {
                if self.baselines.contains_key(&key) {
                    self.dirty_during_flight.insert(key);
                    return;
                }
            }
            self.requeue_dirty([key]);
        }
    }

    #[cfg(feature = "interest")]
    pub(crate) fn mark_all_dirty(
        &mut self,
        membership: impl IntoIterator<Item = (Entity, ComponentTypeId)>,
    ) {
        self.requeue_cold(membership);
    }

    #[cfg(test)]
    pub(crate) fn dirty_keys(&self) -> impl Iterator<Item = (Entity, ComponentTypeId)> + '_ {
        self.hot_order
            .iter()
            .copied()
            .filter(|key| self.hot_dirty.contains(key))
            .chain(
                self.cold_order
                    .iter()
                    .copied()
                    .filter(|key| self.cold_dirty.contains(key)),
            )
    }

    pub(crate) fn take_dirty_keys(&mut self, limit: usize) -> Vec<(Entity, ComponentTypeId)> {
        let mut keys = Vec::with_capacity(limit.min(self.hot_dirty.len() + self.cold_dirty.len()));
        while keys.len() < limit {
            let preferred_hot = self.prefer_hot;
            let found = if preferred_hot {
                Self::pop_ordered(&mut self.hot_order, &mut self.hot_dirty)
                    .map(|key| (key, true))
                    .or_else(|| {
                        Self::pop_ordered(&mut self.cold_order, &mut self.cold_dirty)
                            .map(|key| (key, false))
                    })
            } else {
                Self::pop_ordered(&mut self.cold_order, &mut self.cold_dirty)
                    .map(|key| (key, false))
                    .or_else(|| {
                        Self::pop_ordered(&mut self.hot_order, &mut self.hot_dirty)
                            .map(|key| (key, true))
                    })
            };
            let Some((key, was_hot)) = found else {
                break;
            };
            self.prefer_hot = !was_hot;
            keys.push(key);
        }
        keys
    }

    fn pop_ordered(
        order: &mut VecDeque<(Entity, ComponentTypeId)>,
        members: &mut HashSet<(Entity, ComponentTypeId)>,
    ) -> Option<(Entity, ComponentTypeId)> {
        while let Some(key) = order.pop_front() {
            if members.remove(&key) {
                return Some(key);
            }
        }
        None
    }

    fn requeue_cold(&mut self, keys: impl IntoIterator<Item = (Entity, ComponentTypeId)>) {
        for key in keys {
            if !self.hot_dirty.contains(&key) && self.cold_dirty.insert(key) {
                self.cold_order.push_back(key);
            }
        }
    }

    pub(crate) fn requeue_dirty(
        &mut self,
        keys: impl IntoIterator<Item = (Entity, ComponentTypeId)>,
    ) {
        for key in keys {
            if self.oversized.contains(&key) {
                continue;
            }
            self.cold_dirty.remove(&key);
            if self.hot_dirty.insert(key) {
                self.hot_order.push_back(key);
            }
        }
    }

    pub(crate) fn mark_oversized(&mut self, key: (Entity, ComponentTypeId)) {
        self.hot_dirty.remove(&key);
        self.cold_dirty.remove(&key);
        self.dirty_during_flight.remove(&key);
        self.oversized.insert(key);
    }

    pub fn oversized_len(&self) -> usize {
        self.oversized.len()
    }

    pub fn is_oversized(&self, key: (Entity, ComponentTypeId)) -> bool {
        self.oversized.contains(&key)
    }

    pub(crate) fn available_pending_slots(&self) -> usize {
        self.max_pending_entries.saturating_sub(self.pending.len())
    }

    pub(crate) fn heartbeat_due(&self) -> bool {
        self.heartbeat_due_tick.is_some()
    }

    pub(crate) fn record_sent_message(&mut self, heartbeat_due_tick: Option<u32>) {
        self.heartbeat_due_tick = heartbeat_due_tick;
    }

    pub(crate) fn latest_pending_bytes(
        &self,
        key: (Entity, ComponentTypeId),
    ) -> Option<&Arc<[u8]>> {
        self.pending.get(&key).map(|record| &record.snapshot)
    }

    pub fn pending_snapshot_bytes(&self) -> usize {
        self.pending_snapshot_bytes
    }

    pub fn pending_records(&self) -> &HashMap<(Entity, ComponentTypeId), PendingRecord> {
        &self.pending
    }

    pub(crate) fn replace_pending(
        &mut self,
        entity: Entity,
        component: ComponentTypeId,
        tick: u32,
        bytes: impl Into<Arc<[u8]>>,
    ) -> bool {
        self.insert_pending(entity, component, tick, bytes)
    }

    #[cfg(test)]
    pub(crate) fn clear_dirty(&mut self, key: (Entity, ComponentTypeId)) {
        self.hot_dirty.remove(&key);
        self.cold_dirty.remove(&key);
        self.dirty_during_flight.remove(&key);
        self.oversized.remove(&key);
    }

    pub(crate) fn remove_membership(&mut self, key: (Entity, ComponentTypeId)) {
        self.baselines.remove(&key);
        if let Some(record) = self.pending.remove(&key) {
            self.pending_snapshot_bytes = self
                .pending_snapshot_bytes
                .saturating_sub(record.snapshot.len());
        }
        self.hot_dirty.remove(&key);
        self.hot_order.retain(|queued| *queued != key);
        self.cold_dirty.remove(&key);
        self.cold_order.retain(|queued| *queued != key);
        self.dirty_during_flight.remove(&key);
        self.oversized.remove(&key);
        self.debug_assert_pending_accounting();
    }

    /// Promote any pending entries whose tick is <= `ack_tick` into the
    /// baseline map. Returns the new baseline tick.
    ///
    /// Wraparound-safe: uses signed-delta comparison so a post-wrap ack of
    /// `1` against a `last_acked_tick` of `u32::MAX - 5` correctly advances.
    pub fn advance_ack(&mut self, ack_tick: u32) -> u32 {
        if ack_tick == 0
            || (self.last_acked_tick != 0
                && !matches!(cmp_tick(ack_tick, self.last_acked_tick), Ordering::Greater))
        {
            return self.last_acked_tick;
        }
        // Move all pending entries with tick <= ack into baselines.
        let mut to_promote: Vec<((Entity, ComponentTypeId), u32)> = self
            .pending
            .iter()
            .filter(|(_key, record)| !matches!(cmp_tick(record.tick, ack_tick), Ordering::Greater))
            .map(|(key, record)| (*key, record.tick))
            .collect();
        // Promote in ascending tick order so the latest wins. We sort using
        // the wraparound-safe comparator so two ticks straddling the
        // `u32::MAX -> 0` boundary order correctly.
        to_promote.sort_by(|a, b| cmp_tick(a.1, b.1));
        let mut changed_during_flight = Vec::new();
        for (key, _tick) in to_promote {
            if let Some(record) = self.pending.remove(&key) {
                self.pending_snapshot_bytes = self
                    .pending_snapshot_bytes
                    .saturating_sub(record.snapshot.len());
                self.baselines.insert(key, record.snapshot);
                if self.dirty_during_flight.remove(&key) {
                    changed_during_flight.push(key);
                }
            }
        }
        self.requeue_dirty(changed_during_flight);
        self.last_acked_tick = ack_tick;
        if self
            .heartbeat_due_tick
            .is_some_and(|tick| !matches!(cmp_tick(tick, ack_tick), Ordering::Greater))
        {
            self.heartbeat_due_tick = None;
        }
        self.debug_assert_pending_accounting();
        self.last_acked_tick
    }

    #[cfg(test)]
    fn retain_membership(&mut self, membership: &HashSet<(Entity, ComponentTypeId)>) {
        self.baselines
            .retain(|key, _bytes| membership.contains(key));
        self.pending.retain(|key, _record| membership.contains(key));
        self.recount_pending_snapshot_bytes();
        self.hot_dirty.retain(|key| membership.contains(key));
        let hot_dirty = &self.hot_dirty;
        self.hot_order
            .retain(|key| membership.contains(key) && hot_dirty.contains(key));
        self.cold_dirty.retain(|key| membership.contains(key));
        let cold_dirty = &self.cold_dirty;
        self.cold_order
            .retain(|key| membership.contains(key) && cold_dirty.contains(key));
        self.dirty_during_flight
            .retain(|key| membership.contains(key));
        self.oversized.retain(|key| membership.contains(key));
    }

    #[cfg(feature = "interest")]
    fn retain_relevant_entities(&mut self, relevant_entities: &HashSet<Entity>) {
        self.baselines
            .retain(|(entity, _component), _bytes| relevant_entities.contains(entity));
        self.pending
            .retain(|(entity, _component), _record| relevant_entities.contains(entity));
        self.recount_pending_snapshot_bytes();
        self.hot_dirty
            .retain(|(entity, _component)| relevant_entities.contains(entity));
        let hot_dirty = &self.hot_dirty;
        self.hot_order.retain(|(entity, component)| {
            relevant_entities.contains(entity) && hot_dirty.contains(&(*entity, *component))
        });
        self.cold_dirty
            .retain(|(entity, _component)| relevant_entities.contains(entity));
        let cold_dirty = &self.cold_dirty;
        self.cold_order.retain(|(entity, component)| {
            relevant_entities.contains(entity) && cold_dirty.contains(&(*entity, *component))
        });
        self.dirty_during_flight
            .retain(|(entity, _component)| relevant_entities.contains(entity));
        self.oversized
            .retain(|(entity, _component)| relevant_entities.contains(entity));
    }

    fn recount_pending_snapshot_bytes(&mut self) {
        self.pending_snapshot_bytes = self
            .pending
            .values()
            .map(|record| record.snapshot.len())
            .sum();
        self.debug_assert_pending_accounting();
    }

    fn debug_assert_pending_accounting(&self) {
        debug_assert_eq!(
            self.pending_snapshot_bytes,
            self.pending
                .values()
                .map(|record| record.snapshot.len())
                .sum::<usize>()
        );
    }

    #[cfg(feature = "interest")]
    fn replace_relevancy(
        &mut self,
        relevant_entities: Option<&HashSet<Entity>>,
    ) -> (Vec<Entity>, bool) {
        match relevant_entities {
            Some(current) => {
                let entered = match &self.relevant_entities {
                    Some(previous) => current.difference(previous).copied().collect(),
                    None => current.iter().copied().collect(),
                };
                self.relevant_entities = Some(current.clone());
                self.retain_relevant_entities(current);
                (entered, false)
            }
            None => {
                let became_unrestricted = self.relevant_entities.take().is_some();
                (Vec::new(), became_unrestricted)
            }
        }
    }

    pub fn forget_entity(&mut self, entity: Entity) {
        self.baselines
            .retain(|(entry_entity, _), _| *entry_entity != entity);
        self.pending
            .retain(|(entry_entity, _), _| *entry_entity != entity);
        self.recount_pending_snapshot_bytes();
        self.hot_dirty
            .retain(|(entry_entity, _)| *entry_entity != entity);
        self.hot_order
            .retain(|(entry_entity, _)| *entry_entity != entity);
        self.cold_dirty
            .retain(|(entry_entity, _)| *entry_entity != entity);
        self.cold_order
            .retain(|(entry_entity, _)| *entry_entity != entity);
        self.dirty_during_flight
            .retain(|(entry_entity, _)| *entry_entity != entity);
        self.oversized
            .retain(|(entry_entity, _)| *entry_entity != entity);
        #[cfg(feature = "interest")]
        if let Some(relevant_entities) = &mut self.relevant_entities {
            relevant_entities.remove(&entity);
        }
        self.debug_assert_pending_accounting();
    }
}

/// Per-connection ack state. Server-side resource.
pub struct ReplicationAcks {
    by_conn: HashMap<ConnectionId, ConnectionAckState>,
}

impl ReplicationAcks {
    pub(crate) fn new() -> Self {
        Self {
            by_conn: HashMap::new(),
        }
    }

    pub fn ensure(&mut self, conn: ConnectionId) -> &mut ConnectionAckState {
        self.by_conn.entry(conn).or_default()
    }

    pub fn get(&self, conn: ConnectionId) -> Option<&ConnectionAckState> {
        self.by_conn.get(&conn)
    }

    pub fn get_mut(&mut self, conn: ConnectionId) -> Option<&mut ConnectionAckState> {
        self.by_conn.get_mut(&conn)
    }

    pub fn remove(&mut self, conn: ConnectionId) {
        self.by_conn.remove(&conn);
    }

    pub fn iter(&self) -> impl Iterator<Item = (&ConnectionId, &ConnectionAckState)> {
        self.by_conn.iter()
    }

    pub(crate) fn mark_dirty(&mut self, key: (Entity, ComponentTypeId)) {
        for state in self.by_conn.values_mut() {
            state.mark_dirty(key);
        }
    }

    pub(crate) fn remove_membership(&mut self, key: (Entity, ComponentTypeId)) {
        for state in self.by_conn.values_mut() {
            state.remove_membership(key);
        }
    }

    #[cfg(feature = "interest")]
    pub(crate) fn replace_connection_relevancy(
        &mut self,
        conn: ConnectionId,
        relevant_entities: Option<&HashSet<Entity>>,
    ) -> (Vec<Entity>, bool) {
        self.ensure(conn).replace_relevancy(relevant_entities)
    }

    #[cfg(all(test, feature = "interest"))]
    pub(crate) fn retain_connection_relevancy(
        &mut self,
        conn: ConnectionId,
        relevant_entities: &HashSet<Entity>,
    ) {
        if let Some(state) = self.by_conn.get_mut(&conn) {
            state.replace_relevancy(Some(relevant_entities));
        }
    }
}

impl Default for ReplicationAcks {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for ReplicationAcks {}

// ---------------------------------------------------------------------------
// Client-side cursor
// ---------------------------------------------------------------------------

/// Client-side tracker: the highest tick observed in an incoming
/// `ReplicationMessage`, and the highest tick already acked back to the
/// server. The client sends one `ReplicationAck` per frame whenever the
/// received cursor exceeds the acked cursor.
#[derive(Default)]
pub struct ClientAckCursor {
    pub last_received_tick: u32,
    pub last_acked_tick: u32,
    /// Connection the next ack should target. For W4 we only support a
    /// single upstream server connection per client, so the latest sender
    /// wins.
    pub pending_ack_to: Option<ConnectionId>,
}

impl ClientAckCursor {
    pub(crate) fn new() -> Self {
        Self::default()
    }
}

impl Resource for ClientAckCursor {}

#[cfg(test)]
mod tests;
