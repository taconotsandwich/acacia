use acacia_ecs::World;

use crate::core::net::ConnectionId;

use super::super::bridge::{ReplicationBridgeRole, MAX_REPLICATION_BRIDGE_BATCHES};
use super::super::ecs_ir_wire::{decode_ecs_ir_message, EcsIrMessage};
use super::disconnect::terminal_disconnect;
use super::emit::{flush_pending_replies, send_or_retain_reply};
use super::state::{PendingReply, RuntimeResources};

pub(super) fn process_inbound(world: &mut World, resources: &mut RuntimeResources) {
    flush_pending_replies(world, resources);
    let batches = resources
        .bridge
        .drain_inbound(MAX_REPLICATION_BRIDGE_BATCHES);
    for batch in batches {
        if resources.runtime.role() == ReplicationBridgeRole::Host && batch.peer.0 == 0 {
            continue;
        }
        if !resources.runtime.peers.contains(&batch.peer) {
            continue;
        }
        if !resources.runtime.catalog_usable {
            terminal_disconnect(
                world,
                resources,
                batch.peer,
                "received ECS IR traffic before a committed local catalog".to_owned(),
            );
            continue;
        }
        let message = match decode_ecs_ir_message(&batch.payload) {
            Ok(message) => message,
            Err(error) => {
                terminal_disconnect(
                    world,
                    resources,
                    batch.peer,
                    format!("malformed ECS IR message: {error}"),
                );
                continue;
            }
        };
        match resources.runtime.role() {
            ReplicationBridgeRole::Client => {
                process_client_message(world, resources, batch.peer, message)
            }
            ReplicationBridgeRole::Server | ReplicationBridgeRole::Host => {
                process_server_message(world, resources, batch.peer, message)
            }
            ReplicationBridgeRole::Offline => terminal_disconnect(
                world,
                resources,
                batch.peer,
                "received ECS IR traffic while offline".to_owned(),
            ),
        }
    }
}

fn process_client_message(
    world: &mut World,
    resources: &mut RuntimeResources,
    peer: ConnectionId,
    message: EcsIrMessage,
) {
    match message {
        EcsIrMessage::SchemaOffer(offer) => {
            let generation = offer.generation();
            let acceptance = resources
                .runtime
                .handshake
                .as_mut()
                .ok_or_else(|| "schema handshake is unavailable".to_owned())
                .and_then(|handshake| {
                    handshake
                        .accept_offer(peer, &offer)
                        .map_err(|error| error.to_string())
                });
            let acceptance = match acceptance {
                Ok(acceptance) => acceptance,
                Err(error) => {
                    terminal_disconnect(world, resources, peer, error);
                    return;
                }
            };
            let generation_changed = resources
                .runtime
                .accepted_generations
                .insert(peer, generation)
                .is_some_and(|previous| previous != generation);
            if generation_changed {
                resources.runtime.initial_state.remove_peer(peer);
                if let Err(error) = resources.client.clear_peer(world, peer) {
                    terminal_disconnect(
                        world,
                        resources,
                        peer,
                        format!("failed to reset peer state for a new schema generation: {error}"),
                    );
                    return;
                }
                resources.runtime.pending_replies.remove_peer(peer);
            }
            if let Err(error) =
                send_or_retain_reply(resources, peer, PendingReply::SchemaAccept(acceptance))
            {
                terminal_disconnect(world, resources, peer, error);
            }
        }
        EcsIrMessage::Snapshot(batch) => {
            if !resources
                .runtime
                .handshake
                .as_ref()
                .is_some_and(|handshake| handshake.is_ready(peer))
            {
                terminal_disconnect(
                    world,
                    resources,
                    peer,
                    "snapshot arrived before schema acceptance".to_owned(),
                );
                return;
            }
            let apply = resources
                .runtime
                .catalog
                .as_ref()
                .ok_or_else(|| "script replication catalog is unavailable".to_owned())
                .and_then(|catalog| {
                    resources
                        .client
                        .apply_snapshot(world, peer, catalog, &batch)
                        .map_err(|error| error.to_string())
                });
            match apply {
                Ok(ack) => {
                    if let Err(error) =
                        send_or_retain_reply(resources, peer, PendingReply::Ack(ack))
                    {
                        terminal_disconnect(world, resources, peer, error);
                    }
                }
                Err(error) => terminal_disconnect(world, resources, peer, error),
            }
        }
        EcsIrMessage::InitialStateComplete(sequence) => {
            if let Err(error) = super::readiness::receive_complete(resources, peer, sequence) {
                terminal_disconnect(world, resources, peer, error);
            }
        }
        EcsIrMessage::SchemaAccept(_)
        | EcsIrMessage::Ack(_)
        | EcsIrMessage::InitialStateReady(_) => terminal_disconnect(
            world,
            resources,
            peer,
            "client received a server-incompatible ECS IR message".to_owned(),
        ),
    }
}

fn process_server_message(
    world: &mut World,
    resources: &mut RuntimeResources,
    peer: ConnectionId,
    message: EcsIrMessage,
) {
    match message {
        EcsIrMessage::SchemaAccept(acceptance) => {
            let result = resources
                .runtime
                .handshake
                .as_mut()
                .ok_or_else(|| "schema handshake is unavailable".to_owned())
                .and_then(|handshake| {
                    handshake
                        .complete_acceptance(peer, acceptance)
                        .map_err(|error| error.to_string())
                });
            if let Err(error) = result {
                terminal_disconnect(world, resources, peer, error);
            }
        }
        EcsIrMessage::Ack(ack) => {
            if !resources
                .runtime
                .handshake
                .as_ref()
                .is_some_and(|handshake| handshake.is_ready(peer))
            {
                terminal_disconnect(
                    world,
                    resources,
                    peer,
                    "acknowledgement arrived before schema acceptance".to_owned(),
                );
                return;
            }
            if let Err(error) = resources.server.acknowledge(peer, ack.sequence()) {
                terminal_disconnect(world, resources, peer, error.to_string());
            }
        }
        EcsIrMessage::InitialStateReady(sequence) => {
            if let Err(error) = super::readiness::receive_ready(resources, peer, sequence) {
                terminal_disconnect(world, resources, peer, error);
            }
        }
        EcsIrMessage::SchemaOffer(_)
        | EcsIrMessage::Snapshot(_)
        | EcsIrMessage::InitialStateComplete(_) => terminal_disconnect(
            world,
            resources,
            peer,
            "server received a client-incompatible ECS IR message".to_owned(),
        ),
    }
}
