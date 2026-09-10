use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};

use acacia_core::Resource;

use crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES;
use crate::core::net::ConnectionId;

mod state;

use self::state::{
    clear_protocol_state, ensure_online, mark_inbound_ready, mark_outbound_ready, mint_lease_id,
    remove_peer_batches, validate_inbound_enqueue, validate_outbound_enqueue,
};

pub const MAX_REPLICATION_BRIDGE_PEERS: usize = 1_024;
pub const MAX_REPLICATION_BRIDGE_BATCHES: usize = 1_024;
pub const MAX_REPLICATION_BRIDGE_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER: usize = 64;
pub const MAX_REPLICATION_BRIDGE_BYTES_PER_PEER: usize = MAX_APPLICATION_PAYLOAD_BYTES;
pub const MAX_REPLICATION_BRIDGE_DISCONNECT_REQUESTS: usize = MAX_REPLICATION_BRIDGE_PEERS;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
#[repr(u8)]
pub enum ReplicationBridgeRole {
    #[default]
    Offline = 0,
    Client = 1,
    Server = 2,
    Host = 3,
}

impl ReplicationBridgeRole {
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Self::Offline),
            1 => Some(Self::Client),
            2 => Some(Self::Server),
            3 => Some(Self::Host),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReplicationBridgeBatch {
    pub peer: ConnectionId,
    pub payload: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReplicationBridgeLease {
    pub id: u64,
    pub peer: ConnectionId,
    pub payload_len: usize,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReplicationBridgeDisconnectLease {
    pub id: u64,
    pub peer: ConnectionId,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ReplicationBridgeStatus {
    pub role: ReplicationBridgeRole,
    pub generation: u64,
    pub peer_count: usize,
    pub local_client_id: Option<ConnectionId>,
    pub inbound_batches: usize,
    pub outbound_batches: usize,
    pub queued_bytes: usize,
    pub active_lease: Option<ReplicationBridgeLease>,
}

#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ReplicationBridgeError {
    #[error("replication bridge session is offline")]
    Offline,
    #[error("replication bridge generation must advance")]
    StaleGeneration,
    #[error("replication bridge client identity is invalid or changed during a session")]
    InvalidClientIdentity,
    #[error("replication bridge peer is not connected")]
    UnknownPeer,
    #[error("replication bridge peer has a terminal disconnect pending")]
    DisconnectPending,
    #[error("replication bridge peer capacity exceeded")]
    PeerCapacity,
    #[error("replication bridge queue capacity exceeded")]
    QueueCapacity,
    #[error("replication bridge byte capacity exceeded")]
    ByteCapacity,
    #[error("replication bridge per-peer queue capacity exceeded")]
    PeerQueueCapacity,
    #[error("replication bridge per-peer byte capacity exceeded")]
    PeerByteCapacity,
    #[error("replication bridge disconnect request capacity exceeded")]
    DisconnectCapacity,
    #[error("replication bridge payload exceeds the transport limit")]
    PayloadTooLarge,
    #[error("replication bridge already has an active outbound lease")]
    LeaseActive,
    #[error("replication bridge outbound lease does not match")]
    LeaseMismatch,
    #[error("replication bridge already has an active disconnect lease")]
    DisconnectLeaseActive,
    #[error("replication bridge disconnect lease does not match")]
    DisconnectLeaseMismatch,
    #[error("replication bridge outbound buffer is too small")]
    BufferTooSmall,
    #[error("replication bridge lease identifiers are exhausted")]
    LeaseExhausted,
}

struct LeasedBatch {
    lease: ReplicationBridgeLease,
    batch: ReplicationBridgeBatch,
}

#[derive(Clone, Copy)]
struct DisconnectRequest {
    lease: ReplicationBridgeDisconnectLease,
}

#[derive(Default)]
struct PeerInboundQueue {
    batches: VecDeque<ReplicationBridgeBatch>,
    bytes: usize,
}

#[derive(Default)]
struct PeerOutboundQueue {
    batches: VecDeque<ReplicationBridgeBatch>,
    batch_count: usize,
    bytes: usize,
}

struct BridgeState {
    role: ReplicationBridgeRole,
    generation: u64,
    peers: HashSet<ConnectionId>,
    local_client_id: Option<ConnectionId>,
    disconnect_requests: VecDeque<DisconnectRequest>,
    disconnect_pending: HashSet<ConnectionId>,
    active_disconnect_lease: Option<DisconnectRequest>,
    inbound: HashMap<ConnectionId, PeerInboundQueue>,
    inbound_ready: VecDeque<ConnectionId>,
    inbound_ready_set: HashSet<ConnectionId>,
    inbound_batch_count: usize,
    outbound: HashMap<ConnectionId, PeerOutboundQueue>,
    outbound_ready: VecDeque<ConnectionId>,
    outbound_ready_set: HashSet<ConnectionId>,
    outbound_batch_count: usize,
    active_lease: Option<LeasedBatch>,
    queued_bytes: usize,
    next_lease_id: u64,
}

impl Default for BridgeState {
    fn default() -> Self {
        Self {
            role: ReplicationBridgeRole::Offline,
            generation: 0,
            peers: HashSet::new(),
            local_client_id: None,
            disconnect_requests: VecDeque::new(),
            disconnect_pending: HashSet::new(),
            active_disconnect_lease: None,
            inbound: HashMap::new(),
            inbound_ready: VecDeque::new(),
            inbound_ready_set: HashSet::new(),
            inbound_batch_count: 0,
            outbound: HashMap::new(),
            outbound_ready: VecDeque::new(),
            outbound_ready_set: HashSet::new(),
            outbound_batch_count: 0,
            active_lease: None,
            queued_bytes: 0,
            next_lease_id: 1,
        }
    }
}

#[derive(Clone, Default)]
pub struct ReplicationBridgeSession {
    state: Arc<Mutex<BridgeState>>,
}

impl Resource for ReplicationBridgeSession {}

impl ReplicationBridgeSession {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn transition(
        &self,
        role: ReplicationBridgeRole,
        generation: u64,
    ) -> Result<(), ReplicationBridgeError> {
        let mut state = self.state.lock().expect("replication bridge poisoned");
        if state.role == role && state.generation == generation {
            return Ok(());
        }
        if generation <= state.generation {
            return Err(ReplicationBridgeError::StaleGeneration);
        }
        state.role = role;
        state.generation = generation;
        clear_protocol_state(&mut state);
        Ok(())
    }

    pub(crate) fn restart(
        &self,
        role: ReplicationBridgeRole,
    ) -> Result<u64, ReplicationBridgeError> {
        let mut state = self.state.lock().expect("replication bridge poisoned");
        let generation = state
            .generation
            .checked_add(1)
            .ok_or(ReplicationBridgeError::StaleGeneration)?;
        state.role = role;
        state.generation = generation;
        clear_protocol_state(&mut state);
        Ok(generation)
    }

    pub(crate) fn bind_local_client(
        &self,
        client: Option<ConnectionId>,
    ) -> Result<(), ReplicationBridgeError> {
        let mut state = self.state.lock().expect("replication bridge poisoned");
        ensure_online(&state)?;
        if state.role == ReplicationBridgeRole::Client {
            let client = client
                .filter(|id| id.0 != 0)
                .ok_or(ReplicationBridgeError::InvalidClientIdentity)?;
            if state
                .local_client_id
                .is_some_and(|previous| previous != client)
            {
                return Err(ReplicationBridgeError::InvalidClientIdentity);
            }
            state.local_client_id = Some(client);
        } else if client.is_some() {
            return Err(ReplicationBridgeError::InvalidClientIdentity);
        }
        Ok(())
    }

    pub fn connect_peer(&self, peer: ConnectionId) -> Result<bool, ReplicationBridgeError> {
        let mut state = self.state.lock().expect("replication bridge poisoned");
        ensure_online(&state)?;
        if state.disconnect_pending.contains(&peer) {
            return Err(ReplicationBridgeError::DisconnectPending);
        }
        if state.peers.contains(&peer) {
            return Ok(false);
        }
        if peer.0 == 0 && state.role != ReplicationBridgeRole::Host {
            return Err(ReplicationBridgeError::UnknownPeer);
        }
        if state.peers.len() >= MAX_REPLICATION_BRIDGE_PEERS {
            return Err(ReplicationBridgeError::PeerCapacity);
        }
        state.peers.insert(peer);
        Ok(true)
    }

    pub fn disconnect_peer(&self, peer: ConnectionId) -> bool {
        let mut state = self.state.lock().expect("replication bridge poisoned");
        let existed = state.peers.remove(&peer);
        if state.disconnect_pending.remove(&peer) {
            state
                .disconnect_requests
                .retain(|requested| requested.lease.peer != peer);
            if state
                .active_disconnect_lease
                .is_some_and(|request| request.lease.peer == peer)
            {
                state.active_disconnect_lease = None;
            }
        }
        remove_peer_batches(&mut state, peer);
        existed
    }

    pub fn request_disconnect(&self, peer: ConnectionId) -> Result<bool, ReplicationBridgeError> {
        let mut state = self.state.lock().expect("replication bridge poisoned");
        ensure_online(&state)?;
        if state.disconnect_pending.contains(&peer) {
            return Ok(false);
        }
        if !state.peers.contains(&peer) {
            return Err(ReplicationBridgeError::UnknownPeer);
        }
        let disconnect_count =
            state.disconnect_requests.len() + usize::from(state.active_disconnect_lease.is_some());
        if disconnect_count >= MAX_REPLICATION_BRIDGE_DISCONNECT_REQUESTS {
            return Err(ReplicationBridgeError::DisconnectCapacity);
        }
        let request_id = mint_lease_id(&mut state)?;
        assert!(state.peers.remove(&peer));
        remove_peer_batches(&mut state, peer);
        state.disconnect_pending.insert(peer);
        state.disconnect_requests.push_back(DisconnectRequest {
            lease: ReplicationBridgeDisconnectLease {
                id: request_id,
                peer,
            },
        });
        Ok(true)
    }

    pub fn lease_disconnect_request(
        &self,
    ) -> Result<Option<ReplicationBridgeDisconnectLease>, ReplicationBridgeError> {
        let mut state = self.state.lock().expect("replication bridge poisoned");
        ensure_online(&state)?;
        if state.active_disconnect_lease.is_some() {
            return Err(ReplicationBridgeError::DisconnectLeaseActive);
        }
        let Some(request) = state.disconnect_requests.pop_front() else {
            return Ok(None);
        };
        let lease = request.lease;
        state.active_disconnect_lease = Some(request);
        Ok(Some(lease))
    }

    pub fn complete_disconnect_request(
        &self,
        lease_id: u64,
        accepted: bool,
    ) -> Result<(), ReplicationBridgeError> {
        let mut state = self.state.lock().expect("replication bridge poisoned");
        let Some(request) = state.active_disconnect_lease.take() else {
            return Err(ReplicationBridgeError::DisconnectLeaseMismatch);
        };
        if request.lease.id != lease_id {
            state.active_disconnect_lease = Some(request);
            return Err(ReplicationBridgeError::DisconnectLeaseMismatch);
        }
        if accepted {
            state.disconnect_pending.remove(&request.lease.peer);
        } else {
            state.disconnect_requests.push_back(request);
        }
        Ok(())
    }

    pub fn push_inbound(
        &self,
        peer: ConnectionId,
        payload: &[u8],
    ) -> Result<(), ReplicationBridgeError> {
        let mut state = self.state.lock().expect("replication bridge poisoned");
        validate_inbound_enqueue(&state, peer, payload)?;
        state.queued_bytes += payload.len();
        state.inbound_batch_count += 1;
        let queue = state.inbound.entry(peer).or_default();
        queue.bytes += payload.len();
        queue.batches.push_back(ReplicationBridgeBatch {
            peer,
            payload: payload.to_vec(),
        });
        mark_inbound_ready(&mut state, peer);
        Ok(())
    }

    pub fn drain_inbound(&self, maximum: usize) -> Vec<ReplicationBridgeBatch> {
        let mut state = self.state.lock().expect("replication bridge poisoned");
        let count = maximum.min(state.inbound_batch_count);
        let mut batches = Vec::with_capacity(count);
        for _ in 0..count {
            let peer = state
                .inbound_ready
                .pop_front()
                .expect("bounded inbound count lost its ready peer");
            assert!(state.inbound_ready_set.remove(&peer));
            let (batch, queue_empty) = {
                let queue = state
                    .inbound
                    .get_mut(&peer)
                    .expect("ready inbound peer disappeared while locked");
                let batch = queue
                    .batches
                    .pop_front()
                    .expect("ready inbound peer has no queued batch");
                queue.bytes -= batch.payload.len();
                let queue_empty = queue.batches.is_empty();
                (batch, queue_empty)
            };
            state.queued_bytes -= batch.payload.len();
            state.inbound_batch_count -= 1;
            if queue_empty {
                let removed = state
                    .inbound
                    .remove(&peer)
                    .expect("empty inbound peer disappeared while locked");
                debug_assert_eq!(removed.bytes, 0);
            } else {
                mark_inbound_ready(&mut state, peer);
            }
            batches.push(batch);
        }
        batches
    }

    pub fn enqueue_outbound(
        &self,
        peer: ConnectionId,
        payload: Vec<u8>,
    ) -> Result<(), ReplicationBridgeError> {
        let mut state = self.state.lock().expect("replication bridge poisoned");
        validate_outbound_enqueue(&state, peer, &payload)?;
        state.queued_bytes += payload.len();
        state.outbound_batch_count += 1;
        let queue = state.outbound.entry(peer).or_default();
        queue.batch_count += 1;
        queue.bytes += payload.len();
        queue
            .batches
            .push_back(ReplicationBridgeBatch { peer, payload });
        mark_outbound_ready(&mut state, peer);
        Ok(())
    }

    pub fn next_outbound_len(&self) -> Result<Option<usize>, ReplicationBridgeError> {
        let state = self.state.lock().expect("replication bridge poisoned");
        ensure_online(&state)?;
        if state.active_lease.is_some() {
            return Err(ReplicationBridgeError::LeaseActive);
        }
        let Some(peer) = state.outbound_ready.front() else {
            return Ok(None);
        };
        let batch = state
            .outbound
            .get(peer)
            .and_then(|queue| queue.batches.front())
            .expect("ready outbound peer has no queued batch");
        Ok(Some(batch.payload.len()))
    }

    pub fn lease_outbound_into(
        &self,
        output: &mut [u8],
    ) -> Result<Option<ReplicationBridgeLease>, ReplicationBridgeError> {
        let mut state = self.state.lock().expect("replication bridge poisoned");
        ensure_online(&state)?;
        if state.active_lease.is_some() {
            return Err(ReplicationBridgeError::LeaseActive);
        }
        let Some(peer) = state.outbound_ready.front().copied() else {
            return Ok(None);
        };
        let batch = state
            .outbound
            .get(&peer)
            .and_then(|queue| queue.batches.front())
            .expect("ready outbound peer has no queued batch");
        if output.len() < batch.payload.len() {
            return Err(ReplicationBridgeError::BufferTooSmall);
        }
        let lease_id = mint_lease_id(&mut state)?;
        let selected_peer = state
            .outbound_ready
            .pop_front()
            .expect("outbound ready peer disappeared while locked");
        debug_assert_eq!(selected_peer, peer);
        assert!(state.outbound_ready_set.remove(&peer));
        let queue = state
            .outbound
            .get_mut(&peer)
            .expect("ready outbound peer disappeared while locked");
        let batch = queue
            .batches
            .pop_front()
            .expect("ready outbound peer has no queued batch");
        if !queue.batches.is_empty() {
            mark_outbound_ready(&mut state, peer);
        }
        output[..batch.payload.len()].copy_from_slice(&batch.payload);
        let lease = ReplicationBridgeLease {
            id: lease_id,
            peer: batch.peer,
            payload_len: batch.payload.len(),
        };
        state.active_lease = Some(LeasedBatch { lease, batch });
        Ok(Some(lease))
    }

    pub fn complete_outbound(
        &self,
        lease_id: u64,
        accepted: bool,
    ) -> Result<(), ReplicationBridgeError> {
        let mut state = self.state.lock().expect("replication bridge poisoned");
        let Some(active) = state.active_lease.take() else {
            return Err(ReplicationBridgeError::LeaseMismatch);
        };
        if active.lease.id != lease_id {
            state.active_lease = Some(active);
            return Err(ReplicationBridgeError::LeaseMismatch);
        }
        let peer = active.batch.peer;
        if accepted {
            state.queued_bytes -= active.batch.payload.len();
            state.outbound_batch_count -= 1;
            let remove_queue = {
                let queue = state
                    .outbound
                    .get_mut(&peer)
                    .expect("leased outbound peer disappeared while active");
                queue.batch_count -= 1;
                queue.bytes -= active.batch.payload.len();
                queue.batch_count == 0
            };
            if remove_queue {
                let removed = state
                    .outbound
                    .remove(&peer)
                    .expect("empty outbound peer disappeared while active");
                debug_assert!(removed.batches.is_empty());
                debug_assert_eq!(removed.bytes, 0);
                state.outbound_ready_set.remove(&peer);
                state.outbound_ready.retain(|ready| *ready != peer);
            }
        } else {
            let queue = state
                .outbound
                .get_mut(&peer)
                .expect("leased outbound peer disappeared while active");
            queue.batches.push_front(active.batch);
            mark_outbound_ready(&mut state, peer);
        }
        Ok(())
    }

    pub fn status(&self) -> ReplicationBridgeStatus {
        let state = self.state.lock().expect("replication bridge poisoned");
        ReplicationBridgeStatus {
            role: state.role,
            generation: state.generation,
            peer_count: state.peers.len(),
            local_client_id: state.local_client_id,
            inbound_batches: state.inbound_batch_count,
            outbound_batches: state.outbound_batch_count,
            queued_bytes: state.queued_bytes,
            active_lease: state.active_lease.as_ref().map(|active| active.lease),
        }
    }

    pub fn peers(&self) -> Vec<ConnectionId> {
        let state = self.state.lock().expect("replication bridge poisoned");
        let mut peers = state.peers.iter().copied().collect::<Vec<_>>();
        peers.sort_unstable_by_key(|peer| peer.0);
        peers
    }
}

#[cfg(test)]
#[path = "../tests/replication/bridge/mod.rs"]
mod tests;
