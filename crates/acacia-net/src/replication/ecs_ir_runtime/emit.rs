use acacia_ecs::World;
use acacia_scripting_core::ScriptMutationJournal;

use crate::core::net::ConnectionId;

use super::super::bridge::{
    ReplicationBridgeError, ReplicationBridgeRole, ReplicationBridgeSession,
};
use super::super::ecs_ir_server::{EcsIrServerEmission, EcsIrServerError};
use super::super::ecs_ir_wire::{EcsIrMessage, EcsIrWireError, encode_ecs_ir_message};
use super::disconnect::{terminal_disconnect, terminal_disconnect_without_world};
use super::state::{EcsIrRuntimeState, PendingReply, RuntimeResources};
use super::status::record_runtime_error_without_peer;
use super::{MAX_PENDING_ECS_IR_REPLIES, MAX_PENDING_ECS_IR_REPLIES_PER_PEER};

pub(super) fn offer_schema_to_servers(resources: &mut RuntimeResources) {
    if !matches!(
        resources.runtime.role(),
        ReplicationBridgeRole::Server | ReplicationBridgeRole::Host
    ) || !resources.runtime.catalog_usable
    {
        return;
    }
    let mut peers = resources.runtime.peers.iter().copied().collect::<Vec<_>>();
    peers.sort_unstable_by_key(|peer| peer.0);
    for peer in peers {
        if resources
            .runtime
            .handshake
            .as_ref()
            .is_some_and(|handshake| handshake.is_ready(peer))
            || resources.runtime.offers_sent.contains(&peer)
        {
            continue;
        }
        let offer = resources
            .runtime
            .handshake
            .as_mut()
            .ok_or_else(|| "schema handshake is unavailable".to_owned())
            .and_then(|handshake| {
                handshake
                    .offer_for_peer(peer)
                    .map_err(|error| error.to_string())
            });
        let offer = match offer {
            Ok(offer) => offer,
            Err(error) => {
                terminal_disconnect_without_world(resources, peer, error);
                continue;
            }
        };
        match enqueue_message(&resources.bridge, peer, &EcsIrMessage::SchemaOffer(offer)) {
            Ok(()) => {
                resources.runtime.offers_sent.insert(peer);
            }
            Err(error) if error.is_global_backpressure() => {}
            Err(error) => {
                terminal_disconnect_without_world(resources, peer, error.to_string());
            }
        }
    }
}

pub(super) fn emit_server_snapshots(world: &mut World, resources: &mut RuntimeResources) {
    if !matches!(
        resources.runtime.role(),
        ReplicationBridgeRole::Server | ReplicationBridgeRole::Host
    ) {
        if let Some(journal) = world.get_resource_mut::<ScriptMutationJournal>() {
            journal.clear();
        }
        return;
    }
    if !resources.runtime.catalog_usable {
        return;
    }
    let ready = resources.runtime.ready_peers();
    let mutations = world.resource::<ScriptMutationJournal>().read();
    let result = resources
        .runtime
        .catalog
        .as_ref()
        .ok_or(EcsIrRuntimeEmitError::CatalogUnavailable)
        .and_then(|catalog| {
            resources
                .server
                .emit(world, catalog, &ready, &resources.bridge, &mutations)
                .map_err(EcsIrRuntimeEmitError::Server)
        });
    match result {
        Ok(emission) => handle_server_emission(world, resources, &emission),
        Err(error) => {
            let message = error.to_string();
            if ready.is_empty() {
                record_runtime_error_without_peer(&mut resources.status, &message);
            } else {
                for peer in ready {
                    terminal_disconnect(world, resources, peer, message.clone());
                }
            }
        }
    }
}

pub(super) fn handle_server_emission(
    world: &mut World,
    resources: &mut RuntimeResources,
    emission: &EcsIrServerEmission,
) {
    for failure in emission.terminal_failures() {
        disconnect_server_peer_failure(world, resources, failure.peer(), failure.error());
    }
    if emission.journal_covered() {
        world.resource_mut::<ScriptMutationJournal>().clear();
    }
}

pub(super) fn disconnect_server_peer_failure(
    world: &mut World,
    resources: &mut RuntimeResources,
    peer: ConnectionId,
    error: &EcsIrServerError,
) {
    terminal_disconnect(world, resources, peer, error.to_string());
}

#[derive(Debug, thiserror::Error)]
enum EcsIrRuntimeEmitError {
    #[error("script replication catalog is unavailable")]
    CatalogUnavailable,
    #[error(transparent)]
    Server(#[from] EcsIrServerError),
}

#[derive(Debug, thiserror::Error)]
enum EcsIrEnqueueError {
    #[error(transparent)]
    Wire(#[from] EcsIrWireError),
    #[error(transparent)]
    Bridge(#[from] ReplicationBridgeError),
}

impl EcsIrEnqueueError {
    fn is_global_backpressure(&self) -> bool {
        matches!(
            self,
            Self::Bridge(
                ReplicationBridgeError::QueueCapacity | ReplicationBridgeError::ByteCapacity
            )
        )
    }
}

fn enqueue_message(
    bridge: &ReplicationBridgeSession,
    peer: ConnectionId,
    message: &EcsIrMessage,
) -> Result<(), EcsIrEnqueueError> {
    let payload = encode_ecs_ir_message(message)?;
    bridge.enqueue_outbound(peer, payload)?;
    Ok(())
}

pub(super) fn send_or_retain_reply(
    resources: &mut RuntimeResources,
    peer: ConnectionId,
    reply: PendingReply,
) -> Result<(), String> {
    if resources.runtime.pending_replies.peer_len(peer) != 0 {
        return retain_reply(&mut resources.runtime, peer, reply);
    }
    match enqueue_message(&resources.bridge, peer, &reply.into_message()) {
        Ok(()) => Ok(()),
        Err(error) if error.is_global_backpressure() => {
            retain_reply(&mut resources.runtime, peer, reply)
        }
        Err(error) => Err(error.to_string()),
    }
}

pub(super) fn retain_reply(
    runtime: &mut EcsIrRuntimeState,
    peer: ConnectionId,
    reply: PendingReply,
) -> Result<(), String> {
    if runtime.pending_replies.len() >= MAX_PENDING_ECS_IR_REPLIES {
        return Err(format!(
            "pending ECS IR reply limit {MAX_PENDING_ECS_IR_REPLIES} exceeded"
        ));
    }
    if runtime.pending_replies.peer_len(peer) >= MAX_PENDING_ECS_IR_REPLIES_PER_PEER {
        return Err(format!(
            "pending ECS IR reply limit {MAX_PENDING_ECS_IR_REPLIES_PER_PEER} exceeded for peer {peer:?}"
        ));
    }
    runtime.pending_replies.push(peer, reply);
    Ok(())
}

pub(super) fn flush_pending_replies(world: &mut World, resources: &mut RuntimeResources) {
    loop {
        let peers_this_round = resources.runtime.pending_replies.peer_count();
        if peers_this_round == 0 {
            return;
        }
        let mut progressed = false;
        for _ in 0..peers_this_round {
            let pending = resources
                .runtime
                .pending_replies
                .front()
                .expect("pending-reply round lost its ready peer");
            if !resources.runtime.peers.contains(&pending.peer) {
                resources.runtime.pending_replies.remove_peer(pending.peer);
                progressed = true;
                continue;
            }
            match enqueue_message(
                &resources.bridge,
                pending.peer,
                &pending.reply.into_message(),
            ) {
                Ok(()) => {
                    resources
                        .runtime
                        .pending_replies
                        .complete_front(pending.peer);
                    progressed = true;
                }
                Err(error) if error.is_global_backpressure() => {
                    resources.runtime.pending_replies.rotate_front(pending.peer);
                }
                Err(error) => {
                    terminal_disconnect(world, resources, pending.peer, error.to_string());
                    progressed = true;
                }
            }
        }
        if !progressed {
            return;
        }
    }
}
