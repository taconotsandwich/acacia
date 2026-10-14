use std::collections::HashSet;

use acacia_ecs::World;

use crate::core::net::ConnectionId;

use super::super::bridge::ReplicationBridgeRole;
use super::state::RuntimeResources;
use super::status::{record_runtime_error, record_terminal_error};

pub(super) fn reconcile_peers(world: &mut World, resources: &mut RuntimeResources) {
    let role = resources.runtime.role();
    let mut connected = resources.bridge.peers().into_iter().collect::<HashSet<_>>();
    let mut pending_cleanup = resources
        .runtime
        .cleanup_pending_peers
        .iter()
        .copied()
        .collect::<Vec<_>>();
    pending_cleanup.sort_unstable_by_key(|peer| peer.0);
    for peer in pending_cleanup {
        if connected.contains(&peer) {
            match resources.bridge.request_disconnect(peer) {
                Ok(_) => {
                    connected.remove(&peer);
                }
                Err(error) => {
                    record_runtime_error(
                        &mut resources.status,
                        peer,
                        &format!("failed to retry terminal disconnect: {error}"),
                    );
                    continue;
                }
            }
        }
        if let Err(error) = forget_peer(world, resources, peer) {
            record_runtime_error(&mut resources.status, peer, &error);
        }
    }

    let mut current = connected
        .into_iter()
        .filter(|peer| !(role == ReplicationBridgeRole::Host && peer.0 == 0))
        .collect::<HashSet<_>>();
    current.retain(|peer| !resources.runtime.cleanup_pending_peers.contains(peer));
    let mut removed = resources
        .runtime
        .peers
        .difference(&current)
        .copied()
        .collect::<Vec<_>>();
    removed.sort_unstable_by_key(|peer| peer.0);
    for peer in removed {
        if let Err(error) = forget_peer(world, resources, peer) {
            record_terminal_error(&mut resources.status, peer, &error);
        }
    }
    resources.runtime.peers.extend(current);
}

pub(super) fn forget_peer(
    world: &mut World,
    resources: &mut RuntimeResources,
    peer: ConnectionId,
) -> Result<(), String> {
    if let Err(error) = resources.client.clear_peer(world, peer) {
        remove_peer_protocol_state(resources, peer);
        resources.runtime.cleanup_pending_peers.insert(peer);
        let _ = resources.bridge.request_disconnect(peer);
        return Err(format!(
            "failed to clean ECS IR state for peer {peer:?}: {error}"
        ));
    }
    remove_peer_protocol_state(resources, peer);
    resources.runtime.cleanup_pending_peers.remove(&peer);
    Ok(())
}

fn remove_peer_protocol_state(resources: &mut RuntimeResources, peer: ConnectionId) {
    resources.runtime.peers.remove(&peer);
    resources.runtime.offers_sent.remove(&peer);
    resources.runtime.accepted_generations.remove(&peer);
    resources.runtime.pending_replies.remove_peer(peer);
    resources.runtime.pending_assets.remove_peer(peer);
    resources.runtime.initial_state.remove_peer(peer);
    if let Some(handshake) = resources.runtime.handshake.as_mut() {
        handshake.remove_peer(peer);
    }
    resources.server.remove_peer(peer);
}
