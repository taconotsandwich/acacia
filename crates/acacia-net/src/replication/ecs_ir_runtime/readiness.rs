use std::collections::{HashMap, HashSet};
use std::num::NonZeroU64;

use acacia_ecs::World;
use acacia_scripting_core::PendingScriptFields;

use crate::core::net::ConnectionId;
use crate::replication::{InboundEntityDomain, InboundEntityLeaseState, NetworkEntityMappings};

use super::super::bridge::{ReplicationBridgeError, ReplicationBridgeRole};
use super::super::ecs_ir_wire::{EcsIrMessage, encode_ecs_ir_message};
use super::disconnect::terminal_disconnect;
use super::state::RuntimeResources;

#[derive(Default)]
pub(super) struct InitialStateProgress {
    sent: HashMap<ConnectionId, Option<NonZeroU64>>,
    awaiting: HashMap<ConnectionId, Option<NonZeroU64>>,
    pub(super) hydrated: HashSet<ConnectionId>,
}

impl InitialStateProgress {
    pub(super) fn remove_peer(&mut self, peer: ConnectionId) {
        self.sent.remove(&peer);
        self.awaiting.remove(&peer);
        self.hydrated.remove(&peer);
    }
}

pub(super) fn receive_complete(
    resources: &mut RuntimeResources,
    peer: ConnectionId,
    sequence: Option<NonZeroU64>,
) -> Result<(), String> {
    if !resources
        .runtime
        .handshake
        .as_ref()
        .is_some_and(|handshake| handshake.is_ready(peer))
    {
        return Err("initial state completed before schema acceptance".into());
    }
    if resources.client.last_applied(peer) != sequence {
        return Err("initial state completion does not match the applied sequence".into());
    }
    let progress = &mut resources.runtime.initial_state;
    if progress.awaiting.contains_key(&peer) || progress.hydrated.contains(&peer) {
        return Err("duplicate initial state completion".into());
    }
    progress.awaiting.insert(peer, sequence);
    Ok(())
}

pub(super) fn receive_ready(
    resources: &mut RuntimeResources,
    peer: ConnectionId,
    sequence: Option<NonZeroU64>,
) -> Result<(), String> {
    let progress = &mut resources.runtime.initial_state;
    if progress.sent.get(&peer) != Some(&sequence) || progress.hydrated.contains(&peer) {
        return Err("initial state readiness does not match an outstanding completion".into());
    }
    progress.hydrated.insert(peer);
    Ok(())
}

pub(super) fn advance_readiness(world: &mut World, resources: &mut RuntimeResources) {
    let server = matches!(
        resources.runtime.role(),
        ReplicationBridgeRole::Server | ReplicationBridgeRole::Host
    );
    if !server && resources.runtime.role() != ReplicationBridgeRole::Client {
        return;
    }
    let peers = resources.runtime.ready_peers();
    for peer in peers {
        let message = if server {
            if resources.runtime.initial_state.sent.contains_key(&peer)
                || !resources.server.initial_state_emitted(peer)
            {
                continue;
            }
            EcsIrMessage::InitialStateComplete(resources.server.last_retained_sequence(peer))
        } else {
            if resources.runtime.pending_replies.peer_len(peer) != 0 {
                continue;
            }
            let Some(sequence) = resources.runtime.initial_state.awaiting.get(&peer).copied()
            else {
                continue;
            };
            if !attachments_hydrated(world, peer) {
                continue;
            }
            EcsIrMessage::InitialStateReady(sequence)
        };
        let bytes = match encode_ecs_ir_message(&message) {
            Ok(bytes) => bytes,
            Err(error) => {
                terminal_disconnect(world, resources, peer, error.to_string());
                continue;
            }
        };
        match resources.bridge.enqueue_outbound(peer, bytes) {
            Ok(()) => match message {
                EcsIrMessage::InitialStateComplete(sequence) => {
                    resources.runtime.initial_state.sent.insert(peer, sequence);
                }
                EcsIrMessage::InitialStateReady(_) => {
                    resources.runtime.initial_state.awaiting.remove(&peer);
                    resources.runtime.initial_state.hydrated.insert(peer);
                }
                _ => unreachable!("readiness only emits completion or ready"),
            },
            Err(ReplicationBridgeError::QueueCapacity | ReplicationBridgeError::ByteCapacity) => {}
            Err(error) => terminal_disconnect(world, resources, peer, error.to_string()),
        }
    }
}

fn attachments_hydrated(world: &World, peer: ConnectionId) -> bool {
    let Some(mappings) = world.get_resource::<NetworkEntityMappings>() else {
        return false;
    };
    mappings
        .inbound_pairs(peer, InboundEntityDomain::EcsIr)
        .iter()
        .all(|(id, entity)| {
            mappings.inbound_state(peer, *id, InboundEntityDomain::EcsIr)
                == Ok(Some(InboundEntityLeaseState::Active))
                && world.is_alive(*entity)
                && world
                    .get_component::<PendingScriptFields>(*entity)
                    .is_none_or(|pending| pending.is_empty())
        })
}
