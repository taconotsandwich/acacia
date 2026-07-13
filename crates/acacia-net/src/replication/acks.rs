//! Per-connection ack tracking and baseline storage.
//!
//! For each connection the server keeps:
//! - `last_acked_tick`: the highest tick the client has acknowledged.
//! - `baselines`: per (entity, replicated type) the last full snapshot bytes
//!   the client is known to hold. Used to (a) compute deltas relative to the
//!   client's current state and (b) regenerate a full snapshot on
//!   reconnection / ack loss.
//!
//! Baseline storage is per-connection because two clients may have acked
//! different ticks; sending the same wire delta to both would corrupt the
//! laggard. The per-connection baseline is the only correct source for
//! "what does this client think `Health` looks like right now".

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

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
/// 256 entries gives us roughly four ticks of headroom at K=64
/// replicated rows per tick; beyond that we drop the oldest entries
/// (ordered by tick, falling back to insertion order when ties exist),
/// which forces the next ack to fall back to a full snapshot for the
/// dropped (entity, component). That's a graceful degradation: silent
/// clients pay re-ship costs proportional to their misbehaviour
/// without OOMing the server.
const MAX_PENDING_PER_CONN: usize = 256;

/// State the server tracks per connected client.
#[derive(Default)]
pub struct ConnectionAckState {
    /// Highest tick the client has acked. `0` means "no ack yet" -- the next
    /// outgoing message must be a full snapshot.
    pub last_acked_tick: u32,
    /// Per-(entity, component) baseline bytes. Keyed by Rust
    /// `ComponentTypeId` so the server can resolve the encoder. Bytes are
    /// the full bincode-serialised form (output of `encode_full`).
    pub baselines: HashMap<(Entity, ComponentTypeId), Vec<u8>>,
    /// Per-(entity, component, tick) bytes that the server has sent but the
    /// client has not yet acked. Once `last_acked_tick >= tick`, the entry
    /// is promoted into `baselines` (and any older entry replaced).
    ///
    /// Storing the unacked bytes lets us avoid re-encoding on retransmit and
    /// gives us a precise "what did we last send" for the next delta.
    ///
    /// **W9 S-H1**: capped at [`MAX_PENDING_PER_CONN`] entries to bound
    /// memory growth against clients that never ack. See
    /// [`Self::insert_pending`].
    pub pending: HashMap<(Entity, ComponentTypeId, u32), Vec<u8>>,
}

impl ConnectionAckState {
    pub fn new() -> Self {
        Self::default()
    }

    /// W9 S-H1: insert into `pending` while enforcing the
    /// [`MAX_PENDING_PER_CONN`] cap. When full, drops the oldest entry
    /// (smallest tick wins per the wraparound comparator). Dropped
    /// entries lose their unacked baseline; the next sync for the same
    /// (entity, component) will re-encode against the *currently
    /// promoted* baseline (or fall back to a full snapshot if no
    /// promoted baseline exists).
    ///
    /// Returns `true` when the new entry was inserted, `false` when it
    /// was dropped immediately (because the cap was already full of
    /// strictly newer entries -- vanishingly rare in practice).
    pub fn insert_pending(
        &mut self,
        entity: Entity,
        component: ComponentTypeId,
        tick: u32,
        bytes: Vec<u8>,
    ) -> bool {
        if self.pending.len() >= MAX_PENDING_PER_CONN {
            // Find the oldest entry (smallest tick under wraparound
            // semantics).
            let oldest = self
                .pending
                .keys()
                .copied()
                .min_by(|a, b| cmp_tick(a.2, b.2));
            if let Some(key) = oldest {
                // If the incoming entry is strictly older than the
                // oldest, drop it instead.
                if matches!(cmp_tick(tick, key.2), Ordering::Less) {
                    tracing::warn!(
                        target: "acacia_net::replication",
                        "W9 S-H1: incoming pending entry tick={tick} older than the oldest \
                         retained ({}); dropping incoming",
                        key.2
                    );
                    return false;
                }
                self.pending.remove(&key);
                tracing::warn!(
                    target: "acacia_net::replication",
                    "W9 S-H1: pending cap reached ({MAX_PENDING_PER_CONN}); dropped oldest \
                     entry (tick={})",
                    key.2
                );
            }
        }
        self.pending.insert((entity, component, tick), bytes);
        true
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
        // Move all pending entries with tick <= ack (in wraparound-safe order)
        // into baselines, replacing any older baseline. Drop entries strictly
        // older than ack (older pending entries are superseded).
        let mut to_promote: Vec<(Entity, ComponentTypeId, u32)> = self
            .pending
            .keys()
            .filter(|(_, _, t)| !matches!(cmp_tick(*t, ack_tick), Ordering::Greater))
            .copied()
            .collect();
        // Promote in ascending tick order so the latest wins. We sort using
        // the wraparound-safe comparator so two ticks straddling the
        // `u32::MAX -> 0` boundary order correctly.
        to_promote.sort_by(|a, b| cmp_tick(a.2, b.2));
        for key in to_promote {
            if let Some(bytes) = self.pending.remove(&key) {
                self.baselines.insert((key.0, key.1), bytes);
            }
        }
        self.last_acked_tick = ack_tick;
        self.last_acked_tick
    }

    fn retain_membership(&mut self, membership: &HashSet<(Entity, ComponentTypeId)>) {
        self.baselines
            .retain(|key, _bytes| membership.contains(key));
        self.pending.retain(|(entity, component, _tick), _bytes| {
            membership.contains(&(*entity, *component))
        });
    }

    #[cfg(feature = "interest")]
    fn retain_relevant_entities(&mut self, relevant_entities: &HashSet<Entity>) {
        self.baselines
            .retain(|(entity, _component), _bytes| relevant_entities.contains(entity));
        self.pending
            .retain(|(entity, _component, _tick), _bytes| relevant_entities.contains(entity));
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

    pub(crate) fn retain_membership(&mut self, membership: &HashSet<(Entity, ComponentTypeId)>) {
        for state in self.by_conn.values_mut() {
            state.retain_membership(membership);
        }
    }

    #[cfg(feature = "interest")]
    pub(crate) fn retain_connection_relevancy(
        &mut self,
        conn: ConnectionId,
        relevant_entities: &HashSet<Entity>,
    ) {
        if let Some(state) = self.by_conn.get_mut(&conn) {
            state.retain_relevant_entities(relevant_entities);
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
        let cid = ComponentTypeId(42);
        state.pending.insert((e, cid, 1), vec![1, 2, 3]);
        state.pending.insert((e, cid, 2), vec![4, 5, 6]);
        state.pending.insert((e, cid, 3), vec![7, 8, 9]);

        let result = state.advance_ack(2);
        assert_eq!(result, 2);
        // Tick 1 and 2 promoted; the higher-tick (2) wins as the baseline.
        assert_eq!(state.baselines.get(&(e, cid)), Some(&vec![4, 5, 6]));
        // Tick 3 still pending.
        assert!(state.pending.contains_key(&(e, cid, 3)));
        assert!(!state.pending.contains_key(&(e, cid, 1)));
        assert!(!state.pending.contains_key(&(e, cid, 2)));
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
            state.baselines.insert((relevant, component), vec![1]);
            state.baselines.insert((absent, component), vec![2]);
            state.pending.insert((relevant, component, 3), vec![3]);
            state.pending.insert((absent, component, 4), vec![4]);
        }

        acks.retain_connection_relevancy(tracked, &HashSet::from([relevant]));

        let tracked_state = acks.get(tracked).unwrap();
        assert!(tracked_state.baselines.contains_key(&(relevant, component)));
        assert!(!tracked_state.baselines.contains_key(&(absent, component)));
        assert!(tracked_state
            .pending
            .contains_key(&(relevant, component, 3)));
        assert!(!tracked_state.pending.contains_key(&(absent, component, 4)));

        let untracked_state = acks.get(untracked).unwrap();
        assert!(untracked_state.baselines.contains_key(&(absent, component)));
        assert!(untracked_state
            .pending
            .contains_key(&(absent, component, 4)));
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
        state.pending.insert((e, cid, u32::MAX - 4), vec![0xaa; 4]);
        state.pending.insert((e, cid, 1), vec![0xbb; 4]);

        // Ack tick 1 is "after" u32::MAX - 5 under wraparound semantics.
        let new_tick = state.advance_ack(1);
        assert_eq!(new_tick, 1);
        // Latest wins as baseline. With wraparound-safe ordering, u32::MAX-4
        // is before 1, so 1's bytes are the baseline.
        assert_eq!(state.baselines.get(&(e, cid)), Some(&vec![0xbb; 4]));
        assert!(state.pending.is_empty());
    }

    #[test]
    fn first_nonzero_ack_near_max_is_accepted() {
        let mut state = ConnectionAckState::new();
        let entity = Entity::new(1, 1);
        let component = ComponentTypeId(7);
        state
            .pending
            .insert((entity, component, u32::MAX - 2), vec![0xaa]);

        assert_eq!(state.advance_ack(u32::MAX - 1), u32::MAX - 1);
        assert_eq!(state.baselines.get(&(entity, component)), Some(&vec![0xaa]));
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
        state.baselines.insert(retained, vec![1]);
        state.baselines.insert(removed, vec![2]);
        state.pending.insert((retained.0, retained.1, 3), vec![3]);
        state.pending.insert((removed.0, removed.1, 4), vec![4]);

        state.retain_membership(&HashSet::from([retained]));

        assert_eq!(state.baselines.len(), 1);
        assert!(state.baselines.contains_key(&retained));
        assert_eq!(state.pending.len(), 1);
        assert!(state.pending.contains_key(&(retained.0, retained.1, 3)));
    }

    // W9 S-H1: pending insertion respects the MAX_PENDING_PER_CONN cap
    // and drops the oldest entry on overflow.
    #[test]
    fn insert_pending_caps_at_max_per_conn() {
        let mut state = ConnectionAckState::new();
        let e = Entity::new(0, 1);
        let cid = ComponentTypeId(42);
        // Fill the cap.
        for t in 1..=MAX_PENDING_PER_CONN as u32 {
            let inserted = state.insert_pending(e, cid, t, vec![t as u8]);
            assert!(inserted, "tick={t} should have been inserted");
        }
        assert_eq!(state.pending.len(), MAX_PENDING_PER_CONN);
        // One more push: oldest (tick=1) is evicted, new entry retained.
        let inserted = state.insert_pending(e, cid, MAX_PENDING_PER_CONN as u32 + 1, vec![0xff]);
        assert!(inserted);
        assert_eq!(state.pending.len(), MAX_PENDING_PER_CONN);
        assert!(!state.pending.contains_key(&(e, cid, 1)));
        assert!(state
            .pending
            .contains_key(&(e, cid, MAX_PENDING_PER_CONN as u32 + 1)));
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
