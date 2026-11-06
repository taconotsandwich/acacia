use std::cmp::Ordering;
use std::collections::HashSet;

use acacia_ecs::World;

use crate::NetInbox;
use crate::core::net::NetworkSession;
use crate::core::sender::Sender;
use crate::replication::acks::{ClientAckCursor, ReplicationAcks, cmp_tick};
use crate::replication::entity::{InboundEntityDomain, NetworkEntityMappings};
use crate::replication::registry::ReplicationRegistry;
use crate::replication::wire::{ReplicationAck, ReplicationMessage};

use super::client_apply;

pub(super) fn tick_is_newer(candidate: u32, current: u32) -> bool {
    candidate != 0 && (current == 0 || matches!(cmp_tick(candidate, current), Ordering::Greater))
}

pub(super) fn tick_is_newest(candidate: u32, current: Option<u32>) -> bool {
    current.is_none_or(|current| matches!(cmp_tick(candidate, current), Ordering::Greater))
}

// ---------------------------------------------------------------------------
// Client-side: NetApply + ack outbound
// ---------------------------------------------------------------------------

/// Apply received `ReplicationMessage`s on the client, advancing the
/// "highest received tick" counter and queuing an outbound ack.
///
/// W6 INTEGRATION NOTE (NetInbox<ReplicationMessage> dual-consumer):
/// This is the **canonical drainer** of `NetInbox<ReplicationMessage>`
/// when `ReplicationPlugin::client` is installed. After applying each
/// message, we re-publish it into [`ReplicationApplied`] so other
/// subscribers (interpolation, prediction bridge) can observe the
/// applied stream without re-draining the inbox. See
/// `replication/applied.rs` for the design rationale (Option (b) from
/// the W4.5 integration prompt).
pub(crate) fn net_apply_client(world: &mut World) {
    if world.get_resource::<ReplicationRegistry>().is_none() {
        return;
    }
    if world
        .get_resource::<NetInbox<ReplicationMessage>>()
        .is_none()
    {
        return;
    }

    // Drain inbox first so we release the borrow before calling per-entry
    // mutators on `world`.
    let messages = world.resource::<NetInbox<ReplicationMessage>>().drain();

    if messages.is_empty() {
        return;
    }

    let mut highest_tick = None;
    let mut origin = None;
    let mut rejected_peers = HashSet::new();
    let mut accepted = Vec::new();

    for inc in messages {
        if rejected_peers.contains(&inc.from) {
            continue;
        }
        let prepared = match client_apply::prepare_message(world, inc.from, &inc.message) {
            Ok(prepared) => prepared,
            Err(error) => {
                tracing::warn!(
                    target: "acacia_net::replication",
                    "rejecting malformed replication message from {:?}: {}",
                    inc.from,
                    error
                );
                rejected_peers.insert(inc.from);
                continue;
            }
        };
        if let Err(error) = client_apply::apply_message(world, inc.from, &inc.message, prepared) {
            tracing::warn!(
                target: "acacia_net::replication",
                "rejecting replication message from {:?}: {}",
                inc.from,
                error
            );
            rejected_peers.insert(inc.from);
            continue;
        }
        if tick_is_newest(inc.message.tick, highest_tick) {
            highest_tick = Some(inc.message.tick);
            origin = Some(inc.from);
        }
        accepted.push(crate::replication::applied::AppliedMessage {
            from: inc.from,
            channel: inc.channel,
            message: inc.message,
        });
    }

    for peer in rejected_peers {
        if let Some(net) = world.get_resource::<NetworkSession>() {
            if let Err(error) = net.disconnect(peer) {
                tracing::warn!(
                    target: "acacia_net::replication",
                    "failed to enqueue disconnect for {peer:?}: {error}"
                );
            }
        }
    }

    if let Some(applied) =
        world.get_resource_mut::<crate::replication::applied::ReplicationApplied>()
    {
        for message in accepted {
            applied.push(message);
        }
    }

    // Track highest tick for ack send.
    if let Some(highest_tick) = highest_tick {
        if let Some(state) = world.get_resource_mut::<crate::replication::acks::ClientAckCursor>() {
            if tick_is_newer(highest_tick, state.last_received_tick) {
                state.last_received_tick = highest_tick;
                state.pending_ack_to = origin;
            }
        }
    }
}

/// Client-side ack sender. Emits one `ReplicationAck` per tick to the
/// connection that fed us the latest snapshot.
pub(crate) fn net_send_acks(world: &mut World) {
    let sender = match world.get_resource::<Sender<ReplicationAck>>() {
        Some(s) => s.clone(),
        None => return,
    };
    let state = match world.get_resource_mut::<ClientAckCursor>() {
        Some(state) => state,
        None => return,
    };
    if let Err(e) = send_pending_ack_with(state, |conn, ack| sender.send(conn, ack)) {
        tracing::warn!(
            target: "acacia_net::replication",
            "ack send failed: {e}"
        );
    }
}

pub(super) fn send_pending_ack_with<E>(
    state: &mut ClientAckCursor,
    send: impl FnOnce(crate::core::net::ConnectionId, ReplicationAck) -> Result<(), E>,
) -> Result<bool, E> {
    if state.last_received_tick == state.last_acked_tick {
        return Ok(false);
    }
    let Some(conn) = state.pending_ack_to else {
        return Ok(false);
    };
    let tick = state.last_received_tick;
    send(conn, ReplicationAck { tick })?;
    state.last_acked_tick = tick;
    Ok(true)
}

/// Server-side: drain incoming acks, advance per-connection baseline.
pub(crate) fn net_recv_acks(world: &mut World) {
    if world.get_resource::<NetInbox<ReplicationAck>>().is_none() {
        return;
    }
    let incoming = world.resource::<NetInbox<ReplicationAck>>().drain();
    if incoming.is_empty() {
        return;
    }
    let acks = match world.get_resource_mut::<ReplicationAcks>() {
        Some(a) => a,
        None => return,
    };
    for inc in incoming {
        let state = acks.ensure(inc.from);
        state.advance_ack(inc.message.tick);
    }
}

/// Server-side: drop `ReplicationAcks` entries for connections that have
/// disconnected since the last frame.
///
/// Without this, `ConnectionAckState::baselines` and `::pending` would grow
/// indefinitely with entries for dead clients — see the W4.5
/// correctness/integration review (B2).
pub fn net_recv_disconnect(world: &mut World) {
    let to_remove: Vec<crate::core::net::ConnectionId> =
        match world.read_events::<crate::core::net::NetEvent>() {
            Some(events) => events
                .iter()
                .filter_map(|ev| match ev {
                    crate::core::net::NetEvent::Disconnected { conn, .. } => Some(*conn),
                    _ => None,
                })
                .collect(),
            None => Vec::new(),
        };
    if to_remove.is_empty() {
        return;
    }
    if let Some(acks) = world.get_resource_mut::<ReplicationAcks>() {
        for conn in &to_remove {
            acks.remove(*conn);
        }
    }
    if let Some(mappings) = world.get_resource_mut::<NetworkEntityMappings>() {
        for conn in to_remove {
            mappings.clear_shared_local_peer(conn);
        }
    }
}

pub(crate) fn net_recv_disconnect_client(world: &mut World) {
    let to_remove: Vec<crate::core::net::ConnectionId> =
        match world.read_events::<crate::core::net::NetEvent>() {
            Some(events) => events
                .iter()
                .filter_map(|event| match event {
                    crate::core::net::NetEvent::Disconnected { conn, .. } => Some(*conn),
                    _ => None,
                })
                .collect(),
            None => Vec::new(),
        };
    for conn in to_remove {
        let entities = world
            .get_resource::<NetworkEntityMappings>()
            .map(|mappings| mappings.inbound_pairs(conn, InboundEntityDomain::Components))
            .unwrap_or_default();
        for (network_id, entity) in entities {
            if let Err(error) = client_apply::remove_component_domain_state(world, entity) {
                tracing::error!(
                    target: "acacia_net::replication",
                    "failed to clear component state for {conn:?}/{network_id:?}: {error}"
                );
                continue;
            }
            let release = world
                .resource_mut::<NetworkEntityMappings>()
                .release_inbound(conn, network_id, InboundEntityDomain::Components);
            match release {
                Ok(release) if release.physical_removed => {
                    world.despawn(entity);
                }
                Ok(_) => {}
                Err(error) => {
                    tracing::error!(
                        target: "acacia_net::replication",
                        "failed to release component mapping for {conn:?}/{network_id:?}: {error}"
                    );
                }
            }
        }
    }
}
