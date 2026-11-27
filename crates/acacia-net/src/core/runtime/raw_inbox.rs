use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::AtomicUsize;
#[cfg(all(test, feature = "script-bridge"))]
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use crate::core::channel::ChannelKind;
use crate::core::net::ConnectionId;

use super::budgets::{
    INBOX_QUEUE_CAPACITY, RAW_INBOX_BYTE_CAPACITY, RAW_INBOX_BYTE_CAPACITY_PER_PEER,
    RAW_INBOX_GLOBAL_BYTE_CAPACITY, RAW_INBOX_QUEUE_CAPACITY_PER_PEER, release_bytes,
    try_reserve_bytes,
};
use super::{RawInboxEntry, RawInboxPush};

/// Raw-bytes inbox shared queue. Used by the C ABI to surface inbound frames
/// without monomorphising over the managed message type. Both record count and
/// encoded bytes are bounded; a shared atomic budget prevents multiplying the
/// per-type byte cap by an arbitrary number of registrations.
#[cfg(any(feature = "script-bridge", feature = "script-replication"))]
pub(crate) type RawInboxQueue = Arc<Mutex<RawInboxBuffer>>;

#[cfg(any(feature = "script-bridge", feature = "script-replication"))]
#[derive(Default)]
struct RawPeerInbox {
    queue: VecDeque<(ChannelKind, Vec<u8>)>,
    bytes: usize,
}

#[cfg(any(feature = "script-bridge", feature = "script-replication"))]
#[derive(Default)]
pub(super) struct RawInboxBudget {
    pub(super) total_bytes: AtomicUsize,
    peer_bytes: Mutex<HashMap<ConnectionId, usize>>,
}

#[cfg(any(feature = "script-bridge", feature = "script-replication"))]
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

#[cfg(any(feature = "script-bridge", feature = "script-replication"))]
pub(crate) struct RawInboxBuffer {
    pub(crate) lossless: bool,
    peers: HashMap<ConnectionId, RawPeerInbox>,
    ready: VecDeque<ConnectionId>,
    ready_set: HashSet<ConnectionId>,
    len: usize,
    bytes: usize,
    budget: Arc<RawInboxBudget>,
}

#[cfg(any(feature = "script-bridge", feature = "script-replication"))]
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
            let queue = self
                .peers
                .get_mut(&peer)
                .expect("ready raw-inbox peer disappeared");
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
            let removed = self
                .peers
                .remove(&peer)
                .expect("empty raw-inbox peer disappeared");
            debug_assert_eq!(removed.bytes, 0);
        } else {
            self.mark_ready(peer);
        }
        Some((peer, channel, payload))
    }

    pub(super) fn push(
        &mut self,
        from: ConnectionId,
        channel: ChannelKind,
        payload: &[u8],
    ) -> RawInboxPush {
        let mut outcome = RawInboxPush::default();
        if payload.len() > RAW_INBOX_BYTE_CAPACITY {
            outcome.messages_dropped = 1;
            outcome.bytes_dropped = payload.len() as u64;
            return outcome;
        }

        while self.len >= INBOX_QUEUE_CAPACITY
            || self.bytes.saturating_add(payload.len()) > RAW_INBOX_BYTE_CAPACITY
            || self.peer_len(from) >= RAW_INBOX_QUEUE_CAPACITY_PER_PEER
            || self.peer_bytes(from).saturating_add(payload.len())
                > RAW_INBOX_BYTE_CAPACITY_PER_PEER
        {
            if self.lossless {
                outcome.messages_dropped += 1;
                outcome.bytes_dropped += payload.len() as u64;
                return outcome;
            }
            let Some(dropped_bytes) = self.drop_oldest_from_peer(from) else {
                outcome.messages_dropped += 1;
                outcome.bytes_dropped += payload.len() as u64;
                return outcome;
            };
            outcome.messages_dropped += 1;
            outcome.bytes_dropped += dropped_bytes as u64;
        }

        while !self.budget.try_reserve(from, payload.len()) {
            if self.lossless {
                outcome.messages_dropped += 1;
                outcome.bytes_dropped += payload.len() as u64;
                return outcome;
            }
            let Some(dropped_bytes) = self.drop_oldest_from_peer(from) else {
                outcome.messages_dropped += 1;
                outcome.bytes_dropped += payload.len() as u64;
                return outcome;
            };
            outcome.messages_dropped += 1;
            outcome.bytes_dropped += dropped_bytes as u64;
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
            let removed = self
                .peers
                .remove(&peer)
                .expect("empty raw-inbox peer disappeared");
            debug_assert_eq!(removed.bytes, 0);
            self.ready_set.remove(&peer);
            self.ready.retain(|ready| *ready != peer);
        }
        Some(payload_bytes)
    }
}

#[cfg(any(feature = "script-bridge", feature = "script-replication"))]
impl Drop for RawInboxBuffer {
    fn drop(&mut self) {
        for (peer, queue) in &self.peers {
            self.budget.release(*peer, queue.bytes);
        }
    }
}
