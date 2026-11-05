use acacia_ecs::World;

use crate::core::net::ConnectionId;

use super::super::bridge::{MAX_REPLICATION_BRIDGE_BATCHES, ReplicationBridgeRole};
use super::super::ecs_ir_wire::{EcsIrMessage, decode_ecs_ir_message};
use super::disconnect::terminal_disconnect;
use super::emit::{flush_pending_replies, send_or_retain_reply};
use super::pending_assets::WaitingBatch;
use super::state::{PendingReply, RuntimeResources};

pub(super) fn process_inbound(world: &mut World, resources: &mut RuntimeResources) {
    flush_pending_replies(world, resources);
    let mut batches = resources.runtime.pending_assets.drain();
    batches.extend(
        resources
            .bridge
            .drain_inbound(MAX_REPLICATION_BRIDGE_BATCHES)
            .into_iter()
            .map(|batch| WaitingBatch {
                batch,
                since: crate::core::clock::Instant::now(),
            }),
    );
    for waiting in batches {
        let batch = &waiting.batch;
        if resources.runtime.role() == ReplicationBridgeRole::Host && batch.peer.0 == 0 {
            continue;
        }
        if !resources.runtime.peers.contains(&batch.peer) {
            continue;
        }
        if resources.runtime.pending_assets.contains(batch.peer) {
            retain_waiting(world, resources, waiting);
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
                if process_client_message(world, resources, batch.peer, message) {
                    retain_waiting(world, resources, waiting);
                }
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

fn retain_waiting(world: &mut World, resources: &mut RuntimeResources, waiting: WaitingBatch) {
    let peer = waiting.batch.peer;
    if let Err(error) = resources.runtime.pending_assets.push(waiting) {
        terminal_disconnect(world, resources, peer, error.to_owned());
    }
}

fn process_client_message(
    world: &mut World,
    resources: &mut RuntimeResources,
    peer: ConnectionId,
    message: EcsIrMessage,
) -> bool {
    match message {
        EcsIrMessage::Rpc(call) => process_rpc(world, resources, peer, call),
        EcsIrMessage::ClockSample(sample) => {
            if let Err(error) = super::clock::receive(world, resources, peer, sample) {
                terminal_disconnect(world, resources, peer, error);
            }
        }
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
                    return false;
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
                    return false;
                }
                resources.runtime.pending_replies.remove_peer(peer);
                resources.runtime.pending_assets.remove_peer(peer);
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
                return false;
            }
            let Some(catalog) = resources.runtime.catalog.as_ref() else {
                terminal_disconnect(
                    world,
                    resources,
                    peer,
                    "script replication catalog is unavailable".into(),
                );
                return false;
            };
            let apply = resources
                .client
                .apply_snapshot(world, peer, catalog, &batch);
            match apply {
                Ok(ack) => {
                    if let Err(error) =
                        send_or_retain_reply(resources, peer, PendingReply::Ack(ack))
                    {
                        terminal_disconnect(world, resources, peer, error);
                    }
                }
                Err(super::super::ecs_ir_client::EcsIrClientApplyError::NodeAssetNotReady(_)) => {
                    return true;
                }
                Err(error) => terminal_disconnect(world, resources, peer, error.to_string()),
            }
        }
        EcsIrMessage::InitialStateComplete(sequence) => {
            if let Err(error) = super::readiness::receive_complete(resources, peer, sequence) {
                terminal_disconnect(world, resources, peer, error);
            }
        }
        EcsIrMessage::ClockProbe(_)
        | EcsIrMessage::SchemaAccept(_)
        | EcsIrMessage::Ack(_)
        | EcsIrMessage::InitialStateReady(_) => terminal_disconnect(
            world,
            resources,
            peer,
            "client received a server-incompatible ECS IR message".to_owned(),
        ),
    }
    false
}

fn process_server_message(
    world: &mut World,
    resources: &mut RuntimeResources,
    peer: ConnectionId,
    message: EcsIrMessage,
) {
    match message {
        EcsIrMessage::Rpc(call) => process_rpc(world, resources, peer, call),
        EcsIrMessage::ClockProbe(nonce) => {
            if let Err(error) = super::clock::respond(world, resources, peer, nonce) {
                terminal_disconnect(world, resources, peer, error);
            }
        }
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
        EcsIrMessage::ClockSample(_)
        | EcsIrMessage::SchemaOffer(_)
        | EcsIrMessage::Snapshot(_)
        | EcsIrMessage::InitialStateComplete(_) => terminal_disconnect(
            world,
            resources,
            peer,
            "server received a client-incompatible ECS IR message".to_owned(),
        ),
    }
}

fn process_rpc(
    world: &mut World,
    resources: &mut RuntimeResources,
    peer: ConnectionId,
    call: crate::rpc::ScriptRpcCall,
) {
    use crate::rpc::{ScriptRpcError, ScriptRpcInbox, entity::ScriptRpcReceipt};
    let result = (|| {
        if !resources.runtime.initial_state.hydrated.contains(&peer) {
            return Err(ScriptRpcError::PeerNotReady);
        }
        let entity = crate::replication::network_entity(world, call.entity())
            .ok_or(ScriptRpcError::UnknownEntity)?;
        let owner = crate::replication::network_identity(world, entity)
            .ok_or(ScriptRpcError::UnknownEntity)?
            .owner;
        let received_frame = world
            .get_resource::<acacia_scripting_core::time::TimeResource>()
            .map_or(0, |time| time.frame_count);
        let attachment_identity = world
            .get_resource::<ScriptRpcInbox>()
            .and_then(|inbox| inbox.method(call.method()))
            .and_then(|method| {
                crate::rpc::dispatch::attachment_identity(world, entity, method.script_type)
            });
        let receipt = ScriptRpcReceipt {
            attachment_identity,
            sender: peer,
            entity,
            received_frame,
        };
        world
            .get_resource_mut::<ScriptRpcInbox>()
            .ok_or(ScriptRpcError::UnknownMethod)?
            .receive(resources.runtime.role(), receipt, owner, call)
    })();
    if let Err(error) = result {
        terminal_disconnect(world, resources, peer, error.to_string());
    }
}
