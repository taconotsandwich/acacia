use acacia_ecs::World;

use crate::core::net::ConnectionId;

use super::super::bridge::{ReplicationBridgeError, ReplicationBridgeRole};
use super::super::script::ScriptReplicationCatalog;
use super::peers::forget_peer;
use super::state::RuntimeResources;
use super::status::record_terminal_error;

pub(super) fn terminal_disconnect(
    world: &mut World,
    resources: &mut RuntimeResources,
    peer: ConnectionId,
    message: String,
) {
    let disconnect_error = resources
        .bridge
        .request_disconnect(peer)
        .err()
        .filter(|error| *error != ReplicationBridgeError::UnknownPeer);
    let mut message = match forget_peer(world, resources, peer) {
        Ok(()) => message,
        Err(cleanup_error) => format!("{message}; {cleanup_error}"),
    };
    if let Some(error) = disconnect_error {
        message.push_str(&format!("; failed to request terminal disconnect: {error}"));
    }
    if resources.bridge.peers().contains(&peer) {
        resources.runtime.cleanup_pending_peers.insert(peer);
    }
    record_terminal_error(&mut resources.status, peer, &message);
}

pub(super) fn terminal_disconnect_without_world(
    resources: &mut RuntimeResources,
    peer: ConnectionId,
    message: String,
) {
    let disconnect_error = resources
        .bridge
        .request_disconnect(peer)
        .err()
        .filter(|error| *error != ReplicationBridgeError::UnknownPeer);
    resources.runtime.peers.remove(&peer);
    resources.runtime.offers_sent.remove(&peer);
    resources.runtime.accepted_generations.remove(&peer);
    resources.runtime.pending_replies.remove_peer(peer);
    resources.runtime.pending_assets.remove_peer(peer);
    resources.runtime.initial_state.remove_peer(peer);
    if resources.bridge.peers().contains(&peer) {
        resources.runtime.cleanup_pending_peers.insert(peer);
    } else {
        resources.runtime.cleanup_pending_peers.remove(&peer);
    }
    if let Some(handshake) = resources.runtime.handshake.as_mut() {
        handshake.remove_peer(peer);
    }
    resources.server.remove_peer(peer);
    debug_assert_ne!(resources.runtime.role(), ReplicationBridgeRole::Client);
    let message = match disconnect_error {
        Some(error) => format!("{message}; failed to request terminal disconnect: {error}"),
        None => message,
    };
    record_terminal_error(&mut resources.status, peer, &message);
}

pub(super) fn disconnect_all(world: &mut World, resources: &mut RuntimeResources, message: String) {
    let role = resources.runtime.role();
    let mut peers = resources.runtime.peers.iter().copied().collect::<Vec<_>>();
    peers.extend(
        resources
            .bridge
            .peers()
            .into_iter()
            .filter(|peer| !(role == ReplicationBridgeRole::Host && peer.0 == 0)),
    );
    peers.extend(resources.runtime.cleanup_pending_peers.iter().copied());
    peers.sort_unstable_by_key(|peer| peer.0);
    peers.dedup();
    for peer in peers {
        terminal_disconnect(world, resources, peer, message.clone());
    }
}

pub(super) fn refresh_status(resources: &mut RuntimeResources) {
    let bridge = resources.bridge.status();
    resources.status.role = bridge.role;
    resources.status.bridge_generation = bridge.generation;
    resources.status.connected_peers = resources.runtime.peers.len();
    resources.status.ready_peers = resources
        .runtime
        .initial_state
        .hydrated
        .iter()
        .copied()
        .collect();
    resources
        .status
        .ready_peers
        .sort_unstable_by_key(|peer| peer.0);
    resources.status.catalog_revision = resources
        .runtime
        .catalog
        .as_ref()
        .filter(|_| resources.runtime.catalog_usable)
        .map(ScriptReplicationCatalog::registration_revision);
}
