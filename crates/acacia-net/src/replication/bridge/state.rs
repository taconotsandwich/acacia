use crate::core::limits::MAX_APPLICATION_PAYLOAD_BYTES;
use crate::core::net::ConnectionId;

use super::{
    BridgeState, ReplicationBridgeError, ReplicationBridgeRole, MAX_REPLICATION_BRIDGE_BATCHES,
    MAX_REPLICATION_BRIDGE_BATCHES_PER_PEER, MAX_REPLICATION_BRIDGE_BYTES,
    MAX_REPLICATION_BRIDGE_BYTES_PER_PEER,
};

pub(super) fn ensure_online(state: &BridgeState) -> Result<(), ReplicationBridgeError> {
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

pub(super) fn validate_inbound_enqueue(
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

pub(super) fn validate_outbound_enqueue(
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

pub(super) fn mark_inbound_ready(state: &mut BridgeState, peer: ConnectionId) {
    if state.inbound_ready_set.insert(peer) {
        state.inbound_ready.push_back(peer);
    }
}

pub(super) fn mark_outbound_ready(state: &mut BridgeState, peer: ConnectionId) {
    if state.outbound_ready_set.insert(peer) {
        state.outbound_ready.push_back(peer);
    }
}

pub(super) fn mint_lease_id(state: &mut BridgeState) -> Result<u64, ReplicationBridgeError> {
    let lease_id = state.next_lease_id;
    state.next_lease_id = state
        .next_lease_id
        .checked_add(1)
        .ok_or(ReplicationBridgeError::LeaseExhausted)?;
    debug_assert_ne!(lease_id, 0);
    Ok(lease_id)
}

pub(super) fn clear_protocol_state(state: &mut BridgeState) {
    state.peers.clear();
    state.local_client_id = None;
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

pub(super) fn remove_peer_batches(state: &mut BridgeState, peer: ConnectionId) {
    if state.peers.is_empty() {
        state.local_client_id = None;
    }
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
