use std::collections::{HashSet, VecDeque};

use acacia_core::{Entity, Resource};
use acacia_ecs::World;

use crate::core::net::ConnectionId;
use crate::replication::{
    encode_ecs_ir_message, network_identity, EcsIrMessage, EcsIrReplicationStatus,
    EcsIrServerReplication, NetworkEntityId, ReplicationBridgeRole, ReplicationBridgeSession,
};

use super::entity::{ScriptRpcCall, ScriptRpcDirection, ScriptRpcError, ScriptRpcInbox};
use super::RpcTarget;

const MAX_OUTBOUND_CALLS: usize = 1024;
const MAX_OUTBOUND_BYTES: usize = 4 * 1024 * 1024;

struct PendingCall {
    entity: Entity,
    network_entity: NetworkEntityId,
    target: Option<RpcTarget>,
    recipients: Vec<ConnectionId>,
    bytes: Vec<u8>,
}

#[derive(Default)]
pub(crate) struct ScriptRpcOutbox {
    generation: u64,
    calls: VecDeque<PendingCall>,
    bytes: usize,
}

impl Resource for ScriptRpcOutbox {}

impl ScriptRpcOutbox {
    pub(crate) fn clear_pending(&mut self) {
        self.calls.clear();
        self.bytes = 0;
    }

    pub(crate) fn synchronize(&mut self, generation: u64) {
        if self.generation != generation {
            self.generation = generation;
            self.calls.clear();
            self.bytes = 0;
        }
    }
}

/// Queue a method call for the shared world session. Server snapshots are
/// emitted before this queue. Calls wait until the recipient's entity spawn
/// has been retained. Broadcasts include ready peers that can observe the entity.
pub fn queue_script_rpc(
    world: &mut World,
    entity: Entity,
    method: u64,
    input_tick: u32,
    target: Option<RpcTarget>,
    payload: &[u8],
) -> Result<(), ScriptRpcError> {
    if payload.len() > super::entity::MAX_SCRIPT_RPC_PAYLOAD_BYTES {
        return Err(ScriptRpcError::Capacity);
    }
    let bridge = world
        .get_resource::<ReplicationBridgeSession>()
        .ok_or(ScriptRpcError::PeerNotReady)?
        .clone();
    let status = bridge.status();
    let identity = network_identity(world, entity).ok_or(ScriptRpcError::UnknownEntity)?;
    let method_info = world
        .get_resource::<ScriptRpcInbox>()
        .and_then(|inbox| inbox.method(method))
        .ok_or(ScriptRpcError::UnknownMethod)?;
    validate_direction(status.role, method_info.direction, target)?;
    let recipients = resolve_recipients(world, &bridge, entity, target)?;
    if recipients.is_empty() {
        return Ok(());
    }
    let outbox = world
        .get_resource_mut::<ScriptRpcOutbox>()
        .ok_or(ScriptRpcError::PeerNotReady)?;
    outbox.synchronize(status.generation);
    let size = payload.len() + 40;
    if outbox.calls.len() >= MAX_OUTBOUND_CALLS || outbox.bytes + size > MAX_OUTBOUND_BYTES {
        return Err(ScriptRpcError::Capacity);
    }
    let inbox = world.get_resource_mut::<ScriptRpcInbox>().unwrap();
    inbox.synchronize(status.generation, &bridge.peers());
    let sequence = inbox.allocate_sequence()?;
    let call = ScriptRpcCall::new(
        identity.network_id,
        method,
        sequence,
        input_tick,
        payload.to_vec(),
    )
    .map_err(|_| ScriptRpcError::Capacity)?;
    let bytes =
        encode_ecs_ir_message(&EcsIrMessage::Rpc(call)).map_err(|_| ScriptRpcError::Capacity)?;
    let outbox = world.get_resource_mut::<ScriptRpcOutbox>().unwrap();
    outbox.synchronize(status.generation);
    outbox.bytes += bytes.len();
    outbox.calls.push_back(PendingCall {
        entity,
        network_entity: identity.network_id,
        target,
        recipients,
        bytes,
    });
    Ok(())
}

pub(crate) fn validate_direction(
    role: ReplicationBridgeRole,
    direction: ScriptRpcDirection,
    target: Option<RpcTarget>,
) -> Result<(), ScriptRpcError> {
    match (role, direction, target) {
        (ReplicationBridgeRole::Client, ScriptRpcDirection::Server, None)
        | (
            ReplicationBridgeRole::Server | ReplicationBridgeRole::Host,
            ScriptRpcDirection::Client,
            Some(_),
        ) => Ok(()),
        _ => Err(ScriptRpcError::WrongDirection),
    }
}

pub(crate) fn flush_script_rpcs(world: &mut World) {
    let Some(bridge) = world
        .get_resource::<ReplicationBridgeSession>()
        .map(|bridge| bridge.clone())
    else {
        return;
    };
    let Some(mut outbox) = world.remove_resource::<ScriptRpcOutbox>() else {
        return;
    };
    outbox.synchronize(bridge.status().generation);
    let mut blocked = HashSet::new();
    for _ in 0..outbox.calls.len() {
        let mut pending = outbox.calls.pop_front().unwrap();
        outbox.bytes -= pending.bytes.len();
        if network_identity(world, pending.entity)
            .is_none_or(|identity| identity.network_id != pending.network_entity)
        {
            continue;
        }
        let recipients = std::mem::take(&mut pending.recipients);
        let mut remaining = Vec::new();
        for peer in recipients {
            if !peer_ready(world, &bridge, peer) {
                continue;
            }
            if !still_targeted(world, peer, pending.entity, pending.target) {
                continue;
            }
            if pending.target.is_some() && !entity_visible(world, peer, pending.entity) {
                continue;
            }
            let awaiting_spawn = pending.target.is_some()
                && !world
                    .get_resource::<EcsIrServerReplication>()
                    .is_some_and(|server| server.peer_knows_entity(peer, pending.network_entity));
            if blocked.contains(&peer) || awaiting_spawn {
                blocked.insert(peer);
                remaining.push(peer);
                continue;
            }
            if bridge
                .enqueue_outbound(peer, pending.bytes.clone())
                .is_err()
            {
                blocked.insert(peer);
                remaining.push(peer);
            }
        }
        if !remaining.is_empty() {
            pending.recipients = remaining;
            outbox.bytes += pending.bytes.len();
            outbox.calls.push_back(pending);
        }
    }
    world.insert_resource(outbox);
}

fn peer_ready(world: &World, bridge: &ReplicationBridgeSession, peer: ConnectionId) -> bool {
    world
        .get_resource::<EcsIrReplicationStatus>()
        .is_some_and(|status| {
            status.bridge_generation() == bridge.status().generation && status.peer_ready(peer)
        })
        && bridge.peers().contains(&peer)
}

fn resolve_recipients(
    world: &World,
    bridge: &ReplicationBridgeSession,
    entity: Entity,
    target: Option<RpcTarget>,
) -> Result<Vec<ConnectionId>, ScriptRpcError> {
    let peers = bridge.peers();
    let single = match target {
        None => Some(
            *peers
                .first()
                .filter(|_| peers.len() == 1)
                .ok_or(ScriptRpcError::PeerNotReady)?,
        ),
        Some(RpcTarget::Single(peer)) => Some(peer),
        Some(RpcTarget::Owner) => Some(
            network_identity(world, entity)
                .and_then(|identity| identity.owner)
                .ok_or(ScriptRpcError::NotOwner)?,
        ),
        _ => None,
    };
    if let Some(peer) = single {
        if !peer_ready(world, bridge, peer) {
            return Err(ScriptRpcError::PeerNotReady);
        }
        if target.is_some() && !entity_visible(world, peer, entity) {
            return Err(ScriptRpcError::EntityNotVisible);
        }
        Ok(vec![peer])
    } else {
        Ok(peers
            .into_iter()
            .filter(|peer| {
                peer_ready(world, bridge, *peer)
                    && entity_visible(world, *peer, entity)
                    && still_targeted(world, *peer, entity, target)
            })
            .collect())
    }
}

fn entity_visible(world: &World, peer: ConnectionId, entity: Entity) -> bool {
    #[cfg(feature = "interest")]
    {
        world
            .get_resource::<crate::interest::InterestTracker>()
            .is_none_or(|tracker| tracker.client_set(peer).any(|visible| visible == entity))
    }
    #[cfg(not(feature = "interest"))]
    {
        let _ = (world, peer, entity);
        true
    }
}

fn still_targeted(
    world: &World,
    peer: ConnectionId,
    entity: Entity,
    target: Option<RpcTarget>,
) -> bool {
    match target {
        None | Some(RpcTarget::All | RpcTarget::Single(_)) => true,
        Some(RpcTarget::Owner) => {
            network_identity(world, entity).is_some_and(|identity| identity.owner == Some(peer))
        }
        Some(RpcTarget::Others) => {
            network_identity(world, entity).is_some_and(|identity| identity.owner != Some(peer))
        }
        Some(RpcTarget::Observers) => {
            #[cfg(feature = "interest")]
            {
                world
                    .get_resource::<crate::interest::InterestTracker>()
                    .is_some_and(|tracker| {
                        tracker.client_set(peer).any(|visible| visible == entity)
                    })
            }
            #[cfg(not(feature = "interest"))]
            {
                let _ = (world, peer, entity);
                false
            }
        }
    }
}
