use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use super::super::bridge::{
    ReplicationBridgeBatch, MAX_REPLICATION_BRIDGE_BATCHES,
    MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER, MAX_REPLICATION_BRIDGE_BYTES,
    MAX_REPLICATION_BRIDGE_BYTES_PER_PEER,
};
use crate::core::{clock::Instant, net::ConnectionId};

pub(super) struct WaitingBatch {
    pub(super) batch: ReplicationBridgeBatch,
    pub(super) since: Instant,
}

#[derive(Default)]
pub(super) struct PendingAssets {
    queue: VecDeque<WaitingBatch>,
    peers: HashMap<ConnectionId, (usize, usize)>,
    bytes: usize,
}

impl PendingAssets {
    pub(super) fn contains(&self, peer: ConnectionId) -> bool {
        self.peers.contains_key(&peer)
    }

    pub(super) fn push(&mut self, waiting: WaitingBatch) -> Result<(), &'static str> {
        if waiting.since.elapsed() > Duration::from_secs(90) {
            return Err("replicated node asset loading timed out");
        }
        let peer = waiting.batch.peer;
        let bytes = waiting.batch.payload.len();
        let (count, peer_bytes) = self.peers.get(&peer).copied().unwrap_or_default();
        if self.queue.len() >= MAX_REPLICATION_BRIDGE_BATCHES
            || count >= MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER
            || self.bytes + bytes > MAX_REPLICATION_BRIDGE_BYTES
            || peer_bytes + bytes > MAX_REPLICATION_BRIDGE_BYTES_PER_PEER
        {
            return Err("replicated node asset wait queue exceeded its budget");
        }
        self.bytes += bytes;
        self.peers.insert(peer, (count + 1, peer_bytes + bytes));
        self.queue.push_back(waiting);
        Ok(())
    }

    pub(super) fn drain(&mut self) -> VecDeque<WaitingBatch> {
        self.peers.clear();
        self.bytes = 0;
        std::mem::take(&mut self.queue)
    }

    pub(super) fn remove_peer(&mut self, peer: ConnectionId) {
        if let Some((_, bytes)) = self.peers.remove(&peer) {
            self.bytes -= bytes;
            self.queue.retain(|waiting| waiting.batch.peer != peer);
        }
    }

    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }
}
