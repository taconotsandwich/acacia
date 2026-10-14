use acacia_core::Resource;

use crate::core::net::ConnectionId;

use super::super::bridge::ReplicationBridgeRole;
use super::MAX_ECS_IR_RUNTIME_ERROR_BYTES;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EcsIrReplicationStatus {
    pub(super) role: ReplicationBridgeRole,
    pub(super) bridge_generation: u64,
    pub(super) catalog_revision: Option<u64>,
    pub(super) connected_peers: usize,
    pub(super) ready_peers: Vec<ConnectionId>,
    pub(super) terminal_disconnects: u64,
    pub(super) last_error: Option<String>,
}

impl Default for EcsIrReplicationStatus {
    fn default() -> Self {
        Self {
            role: ReplicationBridgeRole::Offline,
            bridge_generation: 0,
            catalog_revision: None,
            connected_peers: 0,
            ready_peers: Vec::new(),
            terminal_disconnects: 0,
            last_error: None,
        }
    }
}

impl Resource for EcsIrReplicationStatus {}

impl EcsIrReplicationStatus {
    pub const fn role(&self) -> ReplicationBridgeRole {
        self.role
    }

    pub const fn bridge_generation(&self) -> u64 {
        self.bridge_generation
    }

    pub const fn catalog_revision(&self) -> Option<u64> {
        self.catalog_revision
    }

    pub const fn catalog_ready(&self) -> bool {
        self.catalog_revision.is_some()
    }

    pub const fn connected_peers(&self) -> usize {
        self.connected_peers
    }

    pub const fn ready_peers(&self) -> usize {
        self.ready_peers.len()
    }

    pub fn peer_ready(&self, peer: ConnectionId) -> bool {
        self.ready_peers
            .binary_search_by_key(&peer.0, |peer| peer.0)
            .is_ok()
    }

    pub(crate) fn current_peer_ready(
        &self,
        bridge: &super::super::bridge::ReplicationBridgeSession,
        peer: ConnectionId,
    ) -> bool {
        let current = bridge.status();
        self.bridge_generation == current.generation
            && self.role == current.role
            && bridge.peers().contains(&peer)
            && self.peer_ready(peer)
    }

    pub const fn terminal_disconnects(&self) -> u64 {
        self.terminal_disconnects
    }

    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }
}

pub(super) fn truncate_error(message: &str) -> String {
    if message.len() <= MAX_ECS_IR_RUNTIME_ERROR_BYTES {
        return message.to_owned();
    }
    let mut end = MAX_ECS_IR_RUNTIME_ERROR_BYTES;
    while !message.is_char_boundary(end) {
        end -= 1;
    }
    message[..end].to_owned()
}

pub(super) fn record_terminal_error(
    status: &mut EcsIrReplicationStatus,
    peer: ConnectionId,
    message: &str,
) {
    tracing::warn!(target: "acacia_net::ecs_ir", ?peer, "{message}");
    status.terminal_disconnects = status.terminal_disconnects.saturating_add(1);
    status.last_error = Some(truncate_error(message));
}

pub(super) fn record_runtime_error(
    status: &mut EcsIrReplicationStatus,
    peer: ConnectionId,
    message: &str,
) {
    tracing::warn!(target: "acacia_net::ecs_ir", ?peer, "{message}");
    status.last_error = Some(truncate_error(message));
}

pub(super) fn record_runtime_error_without_peer(
    status: &mut EcsIrReplicationStatus,
    message: &str,
) {
    tracing::error!(target: "acacia_net::ecs_ir", "{message}");
    status.last_error = Some(truncate_error(message));
}
