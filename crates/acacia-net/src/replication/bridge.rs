use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};

use acacia_core::Resource;

use crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES;
use crate::core::net::ConnectionId;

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

fn ensure_online(state: &BridgeState) -> Result<(), ReplicationBridgeError> {
    if state.role == ReplicationBridgeRole::Offline {
        Err(ReplicationBridgeError::Offline)
    } else {
        Ok(())
    }
}

fn validate_common_enqueue(
    state: &BridgeState,
    peer: ConnectionId,
    payload: &[u8],
) -> Result<(), ReplicationBridgeError> {
    ensure_online(state)?;
    if !state.peers.contains(&peer) {
        return Err(ReplicationBridgeError::UnknownPeer);
    }
    if payload.len() > MAX_APPLICATION_PAYLOAD_BYTES {
        return Err(ReplicationBridgeError::PayloadTooLarge);
    }
    let batch_count = state.inbound_batch_count + state.outbound_batch_count;
    if batch_count >= MAX_REPLICATION_BRIDGE_BATCHES {
        return Err(ReplicationBridgeError::QueueCapacity);
    }
    let next_bytes = state
        .queued_bytes
        .checked_add(payload.len())
        .ok_or(ReplicationBridgeError::ByteCapacity)?;
    if next_bytes > MAX_REPLICATION_BRIDGE_BYTES {
        return Err(ReplicationBridgeError::ByteCapacity);
    }
    Ok(())
}

fn validate_inbound_enqueue(
    state: &BridgeState,
    peer: ConnectionId,
    payload: &[u8],
) -> Result<(), ReplicationBridgeError> {
    validate_common_enqueue(state, peer, payload)?;
    let Some(queue) = state.inbound.get(&peer) else {
        return Ok(());
    };
    if queue.batches.len() >= MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER {
        return Err(ReplicationBridgeError::PeerQueueCapacity);
    }
    let next_bytes = queue
        .bytes
        .checked_add(payload.len())
        .ok_or(ReplicationBridgeError::PeerByteCapacity)?;
    if next_bytes > MAX_REPLICATION_BRIDGE_BYTES_PER_PEER {
        return Err(ReplicationBridgeError::PeerByteCapacity);
    }
    Ok(())
}

fn validate_outbound_enqueue(
    state: &BridgeState,
    peer: ConnectionId,
    payload: &[u8],
) -> Result<(), ReplicationBridgeError> {
    validate_common_enqueue(state, peer, payload)?;
    let Some(queue) = state.outbound.get(&peer) else {
        return Ok(());
    };
    if queue.batch_count >= MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER {
        return Err(ReplicationBridgeError::PeerQueueCapacity);
    }
    let next_bytes = queue
        .bytes
        .checked_add(payload.len())
        .ok_or(ReplicationBridgeError::PeerByteCapacity)?;
    if next_bytes > MAX_REPLICATION_BRIDGE_BYTES_PER_PEER {
        return Err(ReplicationBridgeError::PeerByteCapacity);
    }
    Ok(())
}

fn mark_inbound_ready(state: &mut BridgeState, peer: ConnectionId) {
    if state.inbound_ready_set.insert(peer) {
        state.inbound_ready.push_back(peer);
    }
}

fn mark_outbound_ready(state: &mut BridgeState, peer: ConnectionId) {
    if state.outbound_ready_set.insert(peer) {
        state.outbound_ready.push_back(peer);
    }
}

fn mint_lease_id(state: &mut BridgeState) -> Result<u64, ReplicationBridgeError> {
    let lease_id = state.next_lease_id;
    state.next_lease_id = state
        .next_lease_id
        .checked_add(1)
        .ok_or(ReplicationBridgeError::LeaseExhausted)?;
    debug_assert_ne!(lease_id, 0);
    Ok(lease_id)
}

fn clear_protocol_state(state: &mut BridgeState) {
    state.peers.clear();
    state.disconnect_requests.clear();
    state.disconnect_pending.clear();
    state.active_disconnect_lease = None;
    state.inbound.clear();
    state.inbound_ready.clear();
    state.inbound_ready_set.clear();
    state.inbound_batch_count = 0;
    state.outbound.clear();
    state.outbound_ready.clear();
    state.outbound_ready_set.clear();
    state.outbound_batch_count = 0;
    state.active_lease = None;
    state.queued_bytes = 0;
}

fn remove_peer_batches(state: &mut BridgeState, peer: ConnectionId) {
    if let Some(queue) = state.inbound.remove(&peer) {
        state.queued_bytes -= queue.bytes;
        state.inbound_batch_count -= queue.batches.len();
        state.inbound_ready_set.remove(&peer);
        state.inbound_ready.retain(|ready| *ready != peer);
    }

    if let Some(queue) = state.outbound.remove(&peer) {
        state.queued_bytes -= queue.bytes;
        state.outbound_batch_count -= queue.batch_count;
        state.outbound_ready_set.remove(&peer);
        state.outbound_ready.retain(|ready| *ready != peer);
        if state
            .active_lease
            .as_ref()
            .is_some_and(|active| active.batch.peer == peer)
        {
            state.active_lease = None;
        } else {
            debug_assert_eq!(queue.batch_count, queue.batches.len());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn active_bridge() -> ReplicationBridgeSession {
        let bridge = ReplicationBridgeSession::new();
        bridge.transition(ReplicationBridgeRole::Server, 1).unwrap();
        bridge.connect_peer(ConnectionId(7)).unwrap();
        bridge
    }

    #[test]
    fn role_transition_clears_every_protocol_queue() {
        let bridge = active_bridge();
        bridge.push_inbound(ConnectionId(7), b"in").unwrap();
        bridge
            .enqueue_outbound(ConnectionId(7), b"out".to_vec())
            .unwrap();

        bridge.transition(ReplicationBridgeRole::Client, 2).unwrap();

        let status = bridge.status();
        assert_eq!(status.role, ReplicationBridgeRole::Client);
        assert_eq!(status.generation, 2);
        assert_eq!(status.peer_count, 0);
        assert_eq!(status.inbound_batches, 0);
        assert_eq!(status.outbound_batches, 0);
        assert_eq!(status.queued_bytes, 0);
    }

    #[test]
    fn stale_transition_cannot_restore_old_protocol_state() {
        let bridge = active_bridge();
        assert_eq!(
            bridge.transition(ReplicationBridgeRole::Client, 1),
            Err(ReplicationBridgeError::StaleGeneration)
        );
        assert_eq!(bridge.status().role, ReplicationBridgeRole::Server);
    }

    #[test]
    fn role_transition_clears_disconnect_requests_and_active_lease() {
        let bridge = active_bridge();
        bridge.request_disconnect(ConnectionId(7)).unwrap();
        let stale = bridge.lease_disconnect_request().unwrap().unwrap();

        bridge.transition(ReplicationBridgeRole::Client, 2).unwrap();

        assert_eq!(bridge.lease_disconnect_request().unwrap(), None);
        assert_eq!(
            bridge.complete_disconnect_request(stale.id, true),
            Err(ReplicationBridgeError::DisconnectLeaseMismatch)
        );
        assert!(bridge.connect_peer(ConnectionId(7)).unwrap());
    }

    #[test]
    fn outbound_lease_retries_without_losing_or_reordering_batch() {
        let bridge = active_bridge();
        bridge
            .enqueue_outbound(ConnectionId(7), b"first".to_vec())
            .unwrap();
        bridge
            .enqueue_outbound(ConnectionId(7), b"second".to_vec())
            .unwrap();

        let mut output = [0_u8; 16];
        let first = bridge.lease_outbound_into(&mut output).unwrap().unwrap();
        assert_eq!(&output[..first.payload_len], b"first");
        bridge.complete_outbound(first.id, false).unwrap();

        let retried = bridge.lease_outbound_into(&mut output).unwrap().unwrap();
        assert_eq!(&output[..retried.payload_len], b"first");
        bridge.complete_outbound(retried.id, true).unwrap();

        let second = bridge.lease_outbound_into(&mut output).unwrap().unwrap();
        assert_eq!(&output[..second.payload_len], b"second");
        bridge.complete_outbound(second.id, true).unwrap();
        assert_eq!(bridge.status().queued_bytes, 0);
    }

    #[test]
    fn rejected_peer_does_not_block_another_peers_ordered_queue() {
        let bridge = active_bridge();
        bridge.connect_peer(ConnectionId(8)).unwrap();
        bridge
            .enqueue_outbound(ConnectionId(7), b"a-first".to_vec())
            .unwrap();
        bridge
            .enqueue_outbound(ConnectionId(7), b"a-second".to_vec())
            .unwrap();
        bridge
            .enqueue_outbound(ConnectionId(8), b"b-first".to_vec())
            .unwrap();
        bridge
            .enqueue_outbound(ConnectionId(8), b"b-second".to_vec())
            .unwrap();

        let mut output = [0_u8; 16];
        let a_first = bridge.lease_outbound_into(&mut output).unwrap().unwrap();
        assert_eq!(a_first.peer, ConnectionId(7));
        assert_eq!(&output[..a_first.payload_len], b"a-first");
        bridge.complete_outbound(a_first.id, false).unwrap();

        let b_first = bridge.lease_outbound_into(&mut output).unwrap().unwrap();
        assert_eq!(b_first.peer, ConnectionId(8));
        assert_eq!(&output[..b_first.payload_len], b"b-first");
        bridge.complete_outbound(b_first.id, true).unwrap();

        let a_retry = bridge.lease_outbound_into(&mut output).unwrap().unwrap();
        assert_eq!(a_retry.peer, ConnectionId(7));
        assert_eq!(&output[..a_retry.payload_len], b"a-first");
        bridge.complete_outbound(a_retry.id, false).unwrap();

        let b_second = bridge.lease_outbound_into(&mut output).unwrap().unwrap();
        assert_eq!(b_second.peer, ConnectionId(8));
        assert_eq!(&output[..b_second.payload_len], b"b-second");
        bridge.complete_outbound(b_second.id, true).unwrap();

        let a_final = bridge.lease_outbound_into(&mut output).unwrap().unwrap();
        assert_eq!(a_final.peer, ConnectionId(7));
        assert_eq!(&output[..a_final.payload_len], b"a-first");
        bridge.complete_outbound(a_final.id, true).unwrap();
        let a_second = bridge.lease_outbound_into(&mut output).unwrap().unwrap();
        assert_eq!(a_second.peer, ConnectionId(7));
        assert_eq!(&output[..a_second.payload_len], b"a-second");
        bridge.complete_outbound(a_second.id, true).unwrap();

        assert_eq!(bridge.status().outbound_batches, 0);
        assert_eq!(bridge.status().queued_bytes, 0);
    }

    #[test]
    fn inbound_drain_is_fair_and_preserves_each_peers_order() {
        let bridge = active_bridge();
        bridge.connect_peer(ConnectionId(8)).unwrap();
        bridge.push_inbound(ConnectionId(7), b"a-first").unwrap();
        bridge.push_inbound(ConnectionId(7), b"a-second").unwrap();
        bridge.push_inbound(ConnectionId(8), b"b-first").unwrap();
        bridge.push_inbound(ConnectionId(8), b"b-second").unwrap();

        let drained = bridge.drain_inbound(4);

        assert_eq!(
            drained,
            vec![
                ReplicationBridgeBatch {
                    peer: ConnectionId(7),
                    payload: b"a-first".to_vec(),
                },
                ReplicationBridgeBatch {
                    peer: ConnectionId(8),
                    payload: b"b-first".to_vec(),
                },
                ReplicationBridgeBatch {
                    peer: ConnectionId(7),
                    payload: b"a-second".to_vec(),
                },
                ReplicationBridgeBatch {
                    peer: ConnectionId(8),
                    payload: b"b-second".to_vec(),
                },
            ]
        );
        assert_eq!(bridge.status().queued_bytes, 0);
    }

    #[test]
    fn saturated_inbound_peer_preserves_capacity_for_another_peer() {
        let bridge = active_bridge();
        bridge.connect_peer(ConnectionId(8)).unwrap();
        for _ in 0..MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER {
            bridge.push_inbound(ConnectionId(7), &[]).unwrap();
        }

        assert_eq!(
            bridge.push_inbound(ConnectionId(7), &[]),
            Err(ReplicationBridgeError::PeerQueueCapacity)
        );
        bridge.push_inbound(ConnectionId(8), b"healthy").unwrap();

        let drained = bridge.drain_inbound(2);
        assert_eq!(drained[0].peer, ConnectionId(7));
        assert_eq!(drained[1].peer, ConnectionId(8));
        assert_eq!(drained[1].payload, b"healthy");
    }

    #[test]
    fn failed_lease_probe_does_not_consume_batch() {
        let bridge = active_bridge();
        bridge
            .enqueue_outbound(ConnectionId(7), b"payload".to_vec())
            .unwrap();

        assert_eq!(
            bridge.lease_outbound_into(&mut [0_u8; 3]),
            Err(ReplicationBridgeError::BufferTooSmall)
        );
        assert_eq!(bridge.next_outbound_len().unwrap(), Some(7));
    }

    #[test]
    fn disconnect_drops_only_that_peers_work_and_active_lease() {
        let bridge = active_bridge();
        bridge.connect_peer(ConnectionId(8)).unwrap();
        bridge
            .enqueue_outbound(ConnectionId(7), b"gone".to_vec())
            .unwrap();
        bridge
            .enqueue_outbound(ConnectionId(8), b"kept".to_vec())
            .unwrap();
        let mut output = [0_u8; 8];
        bridge.lease_outbound_into(&mut output).unwrap().unwrap();

        assert!(bridge.disconnect_peer(ConnectionId(7)));
        assert_eq!(bridge.next_outbound_len().unwrap(), Some(4));
        assert_eq!(bridge.status().queued_bytes, 4);
    }

    #[test]
    fn queues_are_bounded_and_reject_unknown_peers() {
        let bridge = active_bridge();
        assert_eq!(
            bridge.push_inbound(ConnectionId(99), b"payload"),
            Err(ReplicationBridgeError::UnknownPeer)
        );

        let oversized = vec![0_u8; MAX_APPLICATION_PAYLOAD_BYTES + 1];
        assert_eq!(
            bridge.enqueue_outbound(ConnectionId(7), oversized),
            Err(ReplicationBridgeError::PayloadTooLarge)
        );

        for _ in 0..MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER {
            bridge
                .enqueue_outbound(ConnectionId(7), Vec::new())
                .unwrap();
        }
        assert_eq!(
            bridge.enqueue_outbound(ConnectionId(7), Vec::new()),
            Err(ReplicationBridgeError::PeerQueueCapacity)
        );
    }

    #[test]
    fn peer_snapshot_is_deterministic() {
        let bridge = active_bridge();
        bridge.connect_peer(ConnectionId(3)).unwrap();
        bridge.connect_peer(ConnectionId(9)).unwrap();
        assert_eq!(
            bridge.peers(),
            vec![ConnectionId(3), ConnectionId(7), ConnectionId(9)]
        );
    }

    #[test]
    fn terminal_disconnect_request_is_leased_until_transport_accepts_it() {
        let bridge = active_bridge();
        bridge
            .enqueue_outbound(ConnectionId(7), b"queued".to_vec())
            .unwrap();

        assert!(bridge.request_disconnect(ConnectionId(7)).unwrap());
        assert!(bridge.peers().is_empty());
        assert_eq!(bridge.status().queued_bytes, 0);
        assert_eq!(
            bridge.connect_peer(ConnectionId(7)),
            Err(ReplicationBridgeError::DisconnectPending)
        );

        let first = bridge.lease_disconnect_request().unwrap().unwrap();
        assert_ne!(first.id, 0);
        assert_eq!(first.peer, ConnectionId(7));
        assert_eq!(
            bridge.lease_disconnect_request(),
            Err(ReplicationBridgeError::DisconnectLeaseActive)
        );
        bridge.complete_disconnect_request(first.id, false).unwrap();

        let retry = bridge.lease_disconnect_request().unwrap().unwrap();
        assert_eq!(retry, first);
        bridge.complete_disconnect_request(retry.id, true).unwrap();
        assert_eq!(bridge.lease_disconnect_request().unwrap(), None);
        assert!(bridge.connect_peer(ConnectionId(7)).unwrap());
    }

    #[test]
    fn disconnect_and_reconnect_remove_exact_peer_queue_state() {
        let bridge = active_bridge();
        bridge.connect_peer(ConnectionId(8)).unwrap();
        bridge
            .enqueue_outbound(ConnectionId(7), b"old-a".to_vec())
            .unwrap();
        bridge
            .enqueue_outbound(ConnectionId(8), b"kept-b".to_vec())
            .unwrap();

        assert!(bridge.disconnect_peer(ConnectionId(7)));
        assert!(bridge.connect_peer(ConnectionId(7)).unwrap());
        bridge
            .enqueue_outbound(ConnectionId(7), b"new-a".to_vec())
            .unwrap();

        let mut output = [0_u8; 8];
        let b = bridge.lease_outbound_into(&mut output).unwrap().unwrap();
        assert_eq!(b.peer, ConnectionId(8));
        assert_eq!(&output[..b.payload_len], b"kept-b");
        bridge.complete_outbound(b.id, true).unwrap();
        let new_a = bridge.lease_outbound_into(&mut output).unwrap().unwrap();
        assert_eq!(new_a.peer, ConnectionId(7));
        assert_eq!(&output[..new_a.payload_len], b"new-a");
        bridge.complete_outbound(new_a.id, true).unwrap();
        assert_eq!(bridge.status().queued_bytes, 0);
    }

    #[test]
    fn observed_disconnect_cancels_queued_and_active_disconnect_requests() {
        let bridge = active_bridge();
        bridge.request_disconnect(ConnectionId(7)).unwrap();
        let lease = bridge.lease_disconnect_request().unwrap().unwrap();

        assert!(!bridge.disconnect_peer(ConnectionId(7)));
        assert_eq!(
            bridge.complete_disconnect_request(lease.id, true),
            Err(ReplicationBridgeError::DisconnectLeaseMismatch)
        );
        assert_eq!(bridge.lease_disconnect_request().unwrap(), None);
        assert!(bridge.connect_peer(ConnectionId(7)).unwrap());
    }
}
