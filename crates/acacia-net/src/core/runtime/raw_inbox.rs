use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::AtomicUsize;
#[cfg(all(test, feature = "script-bridge"))]
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use crate::core::channel::ChannelKind;
use crate::core::net::ConnectionId;

use super::budgets::{
    INBOX_QUEUE_CAPACITY, RAW_INBOX_BYTE_CAPACITY, RAW_INBOX_BYTE_CAPACITY_PER_PEER, RAW_INBOX_GLOBAL_BYTE_CAPACITY,
    RAW_INBOX_QUEUE_CAPACITY_PER_PEER, release_bytes, try_reserve_bytes,
};
use super::{RawInboxEntry, RawInboxPush};

/// Raw-bytes inbox shared queue. Used by the C ABI to surface inbound frames
/// without monomorphising over the managed message type. Both record count and
/// encoded bytes are bounded; a shared atomic budget prevents multiplying the
/// per-type byte cap by an arbitrary number of registrations.
pub(crate) type RawInboxQueue = Arc<Mutex<RawInboxBuffer>>;

#[derive(Default)]
struct RawPeerInbox {
    queue: VecDeque<(ChannelKind, Vec<u8>)>,
    bytes: usize,
}

#[derive(Default)]
pub(super) struct RawInboxBudget {
    pub(super) total_bytes: AtomicUsize,
    peer_bytes: Mutex<HashMap<ConnectionId, usize>>,
}

/// Why a record does not fit, which decides whose records give way.
#[derive(Clone, Copy)]
enum Shortfall {
    /// The sender is over its own share, or the global budget of every raw
    /// inbox is used up: the sender's records give way. The global budget
    /// spans inboxes this one cannot evict from, and each peer's part of it
    /// is capped by `RawInboxBudget`.
    Sender,
    /// The record count every peer of this inbox draws on is used up.
    SharedRecords,
    /// The bytes every peer of this inbox draws on are used up.
    SharedBytes,
}

impl RawInboxBudget {
    fn try_reserve(&self, peer: ConnectionId, bytes: usize) -> bool {
        if bytes == 0 {
            return true;
        }
        let mut peer_bytes = self.peer_bytes.lock().unwrap_or_else(|e| e.into_inner());
        let retained = peer_bytes.get(&peer).copied().unwrap_or(0);
        if retained.saturating_add(bytes) > RAW_INBOX_BYTE_CAPACITY_PER_PEER {
            return false;
        }
        if !try_reserve_bytes(&self.total_bytes, bytes, RAW_INBOX_GLOBAL_BYTE_CAPACITY) {
            return false;
        }
        peer_bytes.insert(peer, retained + bytes);
        true
    }

    fn release(&self, peer: ConnectionId, bytes: usize) {
        if bytes == 0 {
            return;
        }
        let mut peer_bytes = self.peer_bytes.lock().unwrap_or_else(|e| e.into_inner());
        let retained = peer_bytes
            .get_mut(&peer)
            .expect("raw-inbox peer byte budget disappeared");
        assert!(*retained >= bytes, "raw-inbox peer byte budget underflow");
        *retained -= bytes;
        if *retained == 0 {
            peer_bytes.remove(&peer);
        }
        release_bytes(&self.total_bytes, bytes);
    }

    #[cfg(all(test, feature = "script-bridge"))]
    pub(super) fn total_bytes(&self) -> usize {
        self.total_bytes.load(Ordering::Relaxed)
    }
}

pub(crate) struct RawInboxBuffer {
    pub(crate) lossless: bool,
    peers: HashMap<ConnectionId, RawPeerInbox>,
    ready: VecDeque<ConnectionId>,
    ready_set: HashSet<ConnectionId>,
    len: usize,
    bytes: usize,
    budget: Arc<RawInboxBudget>,
}

impl RawInboxBuffer {
    pub(super) fn new(budget: Arc<RawInboxBudget>) -> Self {
        Self {
            lossless: false,
            peers: HashMap::new(),
            ready: VecDeque::new(),
            ready_set: HashSet::new(),
            len: 0,
            bytes: 0,
            budget,
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.len
    }

    #[cfg(feature = "script-bridge")]
    pub(crate) fn front_payload_len(&self) -> Option<usize> {
        let peer = self.ready.front()?;
        self.peers
            .get(peer)
            .and_then(|queue| queue.queue.front())
            .map(|entry| entry.1.len())
    }

    pub(crate) fn pop_front(&mut self) -> Option<RawInboxEntry> {
        let peer = self.ready.pop_front()?;
        assert!(self.ready_set.remove(&peer));
        let ((channel, payload), empty) = {
            let queue = self.peers.get_mut(&peer).expect("ready raw-inbox peer disappeared");
            let entry = queue
                .queue
                .pop_front()
                .expect("ready raw-inbox peer has no queued record");
            queue.bytes -= entry.1.len();
            let empty = queue.queue.is_empty();
            (entry, empty)
        };
        self.len -= 1;
        self.bytes -= payload.len();
        self.budget.release(peer, payload.len());
        if empty {
            let removed = self.peers.remove(&peer).expect("empty raw-inbox peer disappeared");
            debug_assert_eq!(removed.bytes, 0);
        } else {
            self.mark_ready(peer);
        }
        Some((peer, channel, payload))
    }

    /// Stores `payload` from `from`. A sender over its own share loses its
    /// oldest records, or is refused in lossless mode. When a share every peer
    /// of the inbox draws on is used up, the peer holding the most of it gives
    /// way instead, so one flooding peer never shuts the others out: its oldest
    /// records go, or in lossless mode all of them, and the outcome names it in
    /// `disconnect`. A refused lossless sender is named there too.
    pub(super) fn push(&mut self, from: ConnectionId, channel: ChannelKind, payload: &[u8]) -> RawInboxPush {
        let mut outcome = RawInboxPush::default();
        if !self.make_room(from, payload.len(), &mut outcome) {
            outcome.messages_dropped += 1;
            outcome.bytes_dropped += payload.len() as u64;
            if self.lossless {
                outcome.disconnect.push(from);
            }
            return outcome;
        }

        self.bytes += payload.len();
        self.len += 1;
        let queue = self.peers.entry(from).or_default();
        queue.bytes += payload.len();
        queue.queue.push_back((channel, payload.to_vec()));
        self.mark_ready(from);
        outcome.stored = true;
        outcome
    }

    /// Frees room for a record of `bytes` from `from` and reserves it in the
    /// budget, or returns false when the sender's own records would have to
    /// give way and cannot.
    fn make_room(&mut self, from: ConnectionId, bytes: usize, outcome: &mut RawInboxPush) -> bool {
        if bytes > RAW_INBOX_BYTE_CAPACITY {
            return false;
        }
        loop {
            let holder = match self.reserve(from, bytes) {
                Ok(()) => return true,
                Err(Shortfall::Sender) => from,
                Err(Shortfall::SharedRecords) => self.largest_holder(from, |queue| queue.queue.len()),
                Err(Shortfall::SharedBytes) => self.largest_holder(from, |queue| queue.bytes),
            };
            if !self.give_way(holder, from, outcome) {
                return false;
            }
        }
    }

    /// Reserves a record of `bytes` from `from` in the budget when every limit
    /// leaves room for it.
    fn reserve(&self, from: ConnectionId, bytes: usize) -> Result<(), Shortfall> {
        if self.peer_len(from) >= RAW_INBOX_QUEUE_CAPACITY_PER_PEER
            || self.peer_bytes(from).saturating_add(bytes) > RAW_INBOX_BYTE_CAPACITY_PER_PEER
        {
            return Err(Shortfall::Sender);
        }
        if self.len >= INBOX_QUEUE_CAPACITY {
            return Err(Shortfall::SharedRecords);
        }
        if self.bytes.saturating_add(bytes) > RAW_INBOX_BYTE_CAPACITY {
            return Err(Shortfall::SharedBytes);
        }
        if self.budget.try_reserve(from, bytes) {
            Ok(())
        } else {
            Err(Shortfall::Sender)
        }
    }

    /// The peer holding the most by `held`, the sender winning a tie so it
    /// gives way before a peer that holds no more than it does. Other ties go
    /// to the lowest connection id, so the same records give way on every run.
    fn largest_holder(&self, from: ConnectionId, held: impl Fn(&RawPeerInbox) -> usize) -> ConnectionId {
        let mut largest = (from, self.peers.get(&from).map_or(0, &held));
        for (&peer, queue) in &self.peers {
            let amount = held(queue);
            if amount > largest.1 || (amount == largest.1 && largest.0 != from && peer.0 < largest.0.0) {
                largest = (peer, amount);
            }
        }
        largest.0
    }

    /// Makes `holder` give way to a record from `from`: its oldest record goes,
    /// or in lossless mode, where a connected peer loses nothing, every record
    /// of a holder other than the sender goes and the holder is named to be
    /// disconnected. Returns false when nothing could go.
    fn give_way(&mut self, holder: ConnectionId, from: ConnectionId, outcome: &mut RawInboxPush) -> bool {
        if self.lossless && holder == from {
            return false;
        }
        let mut gave_way = false;
        while let Some(bytes) = self.drop_oldest_from_peer(holder) {
            outcome.messages_dropped += 1;
            outcome.bytes_dropped += bytes as u64;
            gave_way = true;
            if !self.lossless {
                break;
            }
        }
        if gave_way && self.lossless {
            outcome.disconnect.push(holder);
        }
        gave_way
    }

    fn peer_len(&self, peer: ConnectionId) -> usize {
        self.peers.get(&peer).map_or(0, |queue| queue.queue.len())
    }

    fn peer_bytes(&self, peer: ConnectionId) -> usize {
        self.peers.get(&peer).map_or(0, |queue| queue.bytes)
    }

    fn mark_ready(&mut self, peer: ConnectionId) {
        if self.ready_set.insert(peer) {
            self.ready.push_back(peer);
        }
    }

    fn drop_oldest_from_peer(&mut self, peer: ConnectionId) -> Option<usize> {
        let (payload_bytes, empty) = {
            let queue = self.peers.get_mut(&peer)?;
            let (_, payload) = queue.queue.pop_front()?;
            queue.bytes -= payload.len();
            (payload.len(), queue.queue.is_empty())
        };
        self.len -= 1;
        self.bytes -= payload_bytes;
        self.budget.release(peer, payload_bytes);
        if empty {
            let removed = self.peers.remove(&peer).expect("empty raw-inbox peer disappeared");
            debug_assert_eq!(removed.bytes, 0);
            self.ready_set.remove(&peer);
            self.ready.retain(|ready| *ready != peer);
        }
        Some(payload_bytes)
    }
}

impl Drop for RawInboxBuffer {
    fn drop(&mut self) {
        for (peer, queue) in &self.peers {
            self.budget.release(*peer, queue.bytes);
        }
    }
}
