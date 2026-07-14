//! Per-connection ack tracking and baseline storage.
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
    pub pending: HashMap<(Entity, ComponentTypeId), PendingRecord>,
    pending_snapshot_bytes: usize,
    max_pending_entries: usize,
    max_pending_snapshot_bytes: usize,
    hot_dirty: HashSet<(Entity, ComponentTypeId)>,
    hot_order: VecDeque<(Entity, ComponentTypeId)>,
    cold_dirty: HashSet<(Entity, ComponentTypeId)>,
    cold_order: VecDeque<(Entity, ComponentTypeId)>,
    dirty_during_flight: HashSet<(Entity, ComponentTypeId)>,
    oversized: HashSet<(Entity, ComponentTypeId)>,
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
                self.dirty_during_flight.insert(key);
                return;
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

    pub(crate) fn latest_pending_bytes(
        &self,
        key: (Entity, ComponentTypeId),
    ) -> Option<&Arc<[u8]>> {
        self.pending.get(&key).map(|record| &record.snapshot)
    }

    pub fn pending_snapshot_bytes(&self) -> usize {
        self.pending_snapshot_bytes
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
mod tests {
    use super::*;

    #[test]
    fn advance_ack_promotes_pending_to_baselines() {
        let mut state = ConnectionAckState::new();
        let e = Entity::new(0, 1);
        let later = Entity::new(1, 1);
        let cid = ComponentTypeId(42);
        state.insert_pending(e, cid, 2, vec![4, 5, 6]);
        state.insert_pending(later, cid, 3, vec![7, 8, 9]);

        let result = state.advance_ack(2);
        assert_eq!(result, 2);
        assert_eq!(state.baselines[&(e, cid)].as_ref(), [4, 5, 6]);
        // Tick 3 still pending.
        assert_eq!(state.pending[&(later, cid)].tick, 3);
        assert!(!state.pending.contains_key(&(e, cid)));
    }

    #[cfg(feature = "interest")]
    #[test]
    fn connection_relevancy_prunes_only_the_tracked_connection() {
        let tracked = ConnectionId(1);
        let untracked = ConnectionId(2);
        let relevant = Entity::new(1, 1);
        let absent = Entity::new(2, 1);
        let component = ComponentTypeId(42);
        let mut acks = ReplicationAcks::new();

        for conn in [tracked, untracked] {
            let state = acks.ensure(conn);
            state
                .baselines
                .insert((relevant, component), vec![1].into());
            state.baselines.insert((absent, component), vec![2].into());
            state.insert_pending(relevant, component, 3, vec![3]);
            state.insert_pending(absent, component, 4, vec![4]);
            state.mark_oversized((absent, component));
        }

        acks.retain_connection_relevancy(tracked, &HashSet::from([relevant]));

        let tracked_state = acks.get(tracked).unwrap();
        assert!(tracked_state.baselines.contains_key(&(relevant, component)));
        assert!(!tracked_state.baselines.contains_key(&(absent, component)));
        assert!(tracked_state.pending.contains_key(&(relevant, component)));
        assert!(!tracked_state.pending.contains_key(&(absent, component)));
        assert!(!tracked_state.is_oversized((absent, component)));

        let untracked_state = acks.get(untracked).unwrap();
        assert!(untracked_state.baselines.contains_key(&(absent, component)));
        assert!(untracked_state.pending.contains_key(&(absent, component)));
        assert!(untracked_state.is_oversized((absent, component)));
    }

    #[test]
    fn advance_ack_ignores_older_acks() {
        let mut state = ConnectionAckState::new();
        state.last_acked_tick = 5;
        let new_tick = state.advance_ack(3);
        assert_eq!(new_tick, 5);
    }

    #[test]
    fn advance_ack_accepts_wraparound_ack() {
        // Mirrors prediction/seq.rs wraparound semantics: a post-wrap ack of
        // `1` against a `last_acked_tick` near `u32::MAX` must be accepted,
        // not discarded.
        let mut state = ConnectionAckState::new();
        state.last_acked_tick = u32::MAX - 5;

        let e = Entity::new(1, 1);
        let cid = ComponentTypeId(7);
        state.insert_pending(e, cid, u32::MAX - 4, vec![0xaa; 4]);
        state.insert_pending(e, cid, 1, vec![0xbb; 4]);

        // Ack tick 1 is "after" u32::MAX - 5 under wraparound semantics.
        let new_tick = state.advance_ack(1);
        assert_eq!(new_tick, 1);
        // Latest wins as baseline. With wraparound-safe ordering, u32::MAX-4
        // is before 1, so 1's bytes are the baseline.
        assert_eq!(state.baselines[&(e, cid)].as_ref(), [0xbb; 4]);
        assert!(state.pending.is_empty());
    }

    #[test]
    fn first_nonzero_ack_near_max_is_accepted() {
        let mut state = ConnectionAckState::new();
        let entity = Entity::new(1, 1);
        let component = ComponentTypeId(7);
        state.insert_pending(entity, component, u32::MAX - 2, vec![0xaa]);

        assert_eq!(state.advance_ack(u32::MAX - 1), u32::MAX - 1);
        assert_eq!(state.baselines[&(entity, component)].as_ref(), [0xaa]);
    }

    #[test]
    fn zero_ack_keeps_the_uninitialized_sentinel() {
        let mut state = ConnectionAckState::new();
        assert_eq!(state.advance_ack(0), 0);
        assert_eq!(state.last_acked_tick, 0);
    }

    #[test]
    fn membership_prunes_baselines_and_pending_together() {
        let mut state = ConnectionAckState::new();
        let retained = (Entity::new(1, 1), ComponentTypeId(7));
        let removed = (Entity::new(2, 1), ComponentTypeId(7));
        state.initialize_membership([retained, removed]);
        state.baselines.insert(retained, vec![1].into());
        state.baselines.insert(removed, vec![2].into());
        state.insert_pending(retained.0, retained.1, 3, vec![3]);
        state.insert_pending(removed.0, removed.1, 4, vec![4]);

        state.retain_membership(&HashSet::from([retained]));

        assert_eq!(state.baselines.len(), 1);
        assert!(state.baselines.contains_key(&retained));
        assert_eq!(state.pending.len(), 1);
        assert!(state.pending.contains_key(&retained));
        assert_eq!(state.pending_snapshot_bytes(), 1);
        assert!(state.dirty_keys().next().is_none());
    }

    #[test]
    fn dirty_admission_is_ordered_and_deduplicated() {
        let component = ComponentTypeId(7);
        let first = (Entity::new(1, 1), component);
        let second = (Entity::new(2, 1), component);
        let third = (Entity::new(3, 1), component);
        let mut state = ConnectionAckState::new();

        state.initialize_membership([first, second, first, third]);
        assert_eq!(
            state.dirty_keys().collect::<Vec<_>>(),
            vec![first, second, third]
        );

        assert_eq!(
            state.take_dirty_keys(usize::MAX),
            vec![first, second, third]
        );
        assert!(state.dirty_keys().next().is_none());

        state.requeue_dirty([second, first, second, third]);
        assert_eq!(
            state.dirty_keys().collect::<Vec<_>>(),
            vec![second, first, third]
        );
    }

    #[test]
    fn available_pending_slots_tracks_the_admission_boundary() {
        let mut state = ConnectionAckState::new();
        let component = ComponentTypeId(7);
        assert_eq!(state.available_pending_slots(), MAX_PENDING_PER_CONN);

        for index in 0..MAX_PENDING_PER_CONN - 1 {
            state.insert_pending(
                Entity::new(index as u32, 1),
                component,
                1,
                vec![index as u8],
            );
        }
        assert_eq!(state.available_pending_slots(), 1);

        state.insert_pending(
            Entity::new(MAX_PENDING_PER_CONN as u32, 1),
            component,
            1,
            vec![0xff],
        );
        assert_eq!(state.available_pending_slots(), 0);
    }

    #[test]
    fn replacing_pending_history_preserves_other_keys_and_capacity() {
        let component = ComponentTypeId(7);
        let replaced = Entity::new(1, 1);
        let retained = Entity::new(2, 1);
        let mut state = ConnectionAckState::new();
        state.insert_pending(replaced, component, 1, vec![1]);
        state.insert_pending(replaced, component, 2, vec![2]);
        state.insert_pending(retained, component, 2, vec![20]);

        assert!(state.replace_pending(replaced, component, 3, vec![3]));

        assert_eq!(state.pending.len(), 2);
        assert_eq!(state.pending[&(replaced, component)].tick, 3);
        assert_eq!(state.pending[&(replaced, component)].snapshot.as_ref(), [3]);
        assert_eq!(
            state.pending[&(retained, component)].snapshot.as_ref(),
            [20]
        );
        assert_eq!(
            state
                .latest_pending_bytes((replaced, component))
                .unwrap()
                .as_ref(),
            [3]
        );
        assert_eq!(state.pending_snapshot_bytes(), 2);
    }

    #[test]
    fn acknowledged_snapshot_stays_dirty_until_current_value_is_compared() {
        let acknowledged = (Entity::new(1, 1), ComponentTypeId(7));
        let unsent = (Entity::new(2, 1), ComponentTypeId(7));
        let mut state = ConnectionAckState::new();
        state.initialize_membership([acknowledged, unsent]);
        state.insert_pending(acknowledged.0, acknowledged.1, 4, vec![4]);

        state.advance_ack(4);

        assert_eq!(state.baselines[&acknowledged].as_ref(), [4]);
        assert_eq!(
            state.dirty_keys().collect::<HashSet<_>>(),
            HashSet::from([unsent])
        );
        state.clear_dirty(acknowledged);
        assert_eq!(
            state.dirty_keys().collect::<HashSet<_>>(),
            HashSet::from([unsent])
        );
    }

    #[test]
    fn newer_pending_snapshot_keeps_key_dirty_after_older_ack() {
        let key = (Entity::new(1, 1), ComponentTypeId(7));
        let mut state = ConnectionAckState::new();
        state.initialize_membership([key]);
        state.insert_pending(key.0, key.1, 4, vec![4]);
        state.mark_dirty(key);
        state.insert_pending(key.0, key.1, 5, vec![5]);

        state.advance_ack(4);

        assert!(!state.baselines.contains_key(&key));
        assert_eq!(state.pending[&key].tick, 5);
        assert!(state.dirty_keys().next().is_none());
        state.advance_ack(5);
        assert_eq!(state.take_dirty_keys(1), vec![key]);
    }

    #[test]
    fn insert_pending_caps_at_max_per_conn() {
        let mut state = ConnectionAckState::new();
        let cid = ComponentTypeId(42);
        // Fill the cap.
        for t in 1..=MAX_PENDING_PER_CONN as u32 {
            let inserted = state.insert_pending(Entity::new(t, 1), cid, t, vec![t as u8]);
            assert!(inserted, "tick={t} should have been inserted");
        }
        assert_eq!(state.pending.len(), MAX_PENDING_PER_CONN);
        // One more push is deferred without damaging acknowledged history.
        let newest = Entity::new(MAX_PENDING_PER_CONN as u32 + 1, 1);
        let inserted =
            state.insert_pending(newest, cid, MAX_PENDING_PER_CONN as u32 + 1, vec![0xff]);
        assert!(!inserted);
        assert_eq!(state.pending.len(), MAX_PENDING_PER_CONN);
        assert!(state.pending.contains_key(&(Entity::new(1, 1), cid)));
        assert!(!state.pending.contains_key(&(newest, cid)));
    }

    #[test]
    fn unacknowledged_full_history_stays_sendable_past_pending_cap() {
        let mut state = ConnectionAckState::new();
        let entity = Entity::new(0, 1);
        let component = ComponentTypeId(42);
        let key = (entity, component);
        state.initialize_membership([key]);

        for tick in 1..=(MAX_PENDING_PER_CONN as u32 + 64) {
            assert!(state.insert_pending(entity, component, tick, vec![tick as u8]));
        }

        assert_eq!(state.pending.len(), 1);
        assert_eq!(state.pending[&key].tick, MAX_PENDING_PER_CONN as u32 + 64);
        assert_eq!(state.pending_snapshot_bytes(), 1);
        assert!(state.dirty_keys().next().is_none());
    }

    #[test]
    fn pending_bytes_bound_257_large_snapshots_without_eviction() {
        let mut state = ConnectionAckState::new();
        let component = ComponentTypeId(42);
        let snapshot: Arc<[u8]> = vec![0x5a; 70 * 1024].into();
        state.configure_pending_limits(512, MAX_PENDING_BYTES_PER_CONN);

        let accepted = (0..257u32)
            .filter(|index| {
                state.insert_pending(
                    Entity::new(*index, 1),
                    component,
                    index + 1,
                    snapshot.clone(),
                )
            })
            .count();
        let expected = MAX_PENDING_BYTES_PER_CONN / snapshot.len();

        assert_eq!(accepted, expected);
        assert_eq!(state.pending.len(), expected);
        assert_eq!(state.pending_snapshot_bytes(), expected * snapshot.len());
        assert!(state.pending.contains_key(&(Entity::new(0, 1), component)));
        assert!(!state
            .pending
            .contains_key(&(Entity::new(expected as u32, 1), component)));
    }

    #[test]
    fn fair_dirty_admission_alternates_hot_and_cold_keys() {
        let component = ComponentTypeId(42);
        let cold_a = (Entity::new(1, 1), component);
        let cold_b = (Entity::new(2, 1), component);
        let hot_a = (Entity::new(3, 1), component);
        let hot_b = (Entity::new(4, 1), component);
        let mut state = ConnectionAckState::new();
        state.initialize_membership([cold_a, cold_b]);
        state.requeue_dirty([hot_a, hot_b]);

        assert_eq!(state.take_dirty_keys(4), vec![hot_a, cold_a, hot_b, cold_b]);
    }

    #[test]
    fn cold_start_16384_keys_is_bounded_and_lossless() {
        const KEY_COUNT: usize = 16_384;
        const BATCH: usize = 256;
        let component = ComponentTypeId(42);
        let mut state = ConnectionAckState::new();
        state.initialize_membership(
            (0..KEY_COUNT).map(|index| (Entity::new(index as u32, 1), component)),
        );

        let mut seen = HashSet::with_capacity(KEY_COUNT);
        let mut batches = 0;
        loop {
            let admitted = state.take_dirty_keys(BATCH);
            if admitted.is_empty() {
                break;
            }
            assert!(admitted.len() <= BATCH);
            seen.extend(admitted);
            batches += 1;
        }

        assert_eq!(batches, KEY_COUNT / BATCH);
        assert_eq!(seen.len(), KEY_COUNT);
        assert!(state.dirty_keys().next().is_none());
    }

    #[test]
    fn dirty_during_flight_survives_until_ack_comparison() {
        let key = (Entity::new(1, 1), ComponentTypeId(42));
        let mut state = ConnectionAckState::new();
        state.initialize_membership([key]);
        state.take_dirty_keys(1);
        assert!(state.insert_pending(key.0, key.1, 7, vec![1]));

        state.mark_dirty(key);
        assert!(state.take_dirty_keys(1).is_empty());
        state.advance_ack(7);

        assert_eq!(state.take_dirty_keys(1), vec![key]);
        assert_eq!(state.baselines[&key].as_ref(), [1]);
    }

    #[test]
    fn cmp_tick_handles_wraparound() {
        assert_eq!(cmp_tick(0, u32::MAX), Ordering::Greater);
        assert_eq!(cmp_tick(u32::MAX, 0), Ordering::Less);
        assert_eq!(cmp_tick(5, 5), Ordering::Equal);
        assert_eq!(cmp_tick(1, u32::MAX - 1), Ordering::Greater);
        assert_eq!(cmp_tick(u32::MAX - 1, 1), Ordering::Less);
    }
}
