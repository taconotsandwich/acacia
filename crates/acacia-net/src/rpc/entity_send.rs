use std::collections::{HashSet, VecDeque};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use acacia_core::{Entity, Resource};
use acacia_ecs::World;

use crate::core::net::ConnectionId;
use crate::replication::{
    encode_ecs_ir_message, network_identity, EcsIrMessage, EcsIrServerReplication, NetworkEntityId,
    NetworkScriptCommands, ReplicationBridgeSession,
};

use super::entity::{ScriptRpcCall, ScriptRpcError, ScriptRpcInbox};
use super::RpcTarget;
use super::{admission::SendState, budget::RpcSendPermit};

struct PendingCall {
    _permit: Arc<RpcSendPermit>,
    prediction_cancelled: Option<Arc<AtomicBool>>,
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
}

impl Resource for ScriptRpcOutbox {}

impl ScriptRpcOutbox {
    pub(crate) fn clear_pending(&mut self) {
        self.calls.clear();
    }

    pub(crate) fn synchronize(&mut self, generation: u64) {
        if self.generation != generation {
            self.generation = generation;
            self.calls.clear();
        }
    }
}

/// Queue a method call for the shared world session. Server snapshots are
/// emitted before this queue. Calls wait until the recipient's entity spawn
/// has been retained. Broadcasts include ready peers that can observe the entity.
/// The call's input tick is the number of the current fixed step.
pub fn queue_script_rpc(
    world: &mut World,
    entity: Entity,
    method: u64,
    target: Option<RpcTarget>,
    payload: &[u8],
) -> Result<(), ScriptRpcError> {
    queue_reserved_rpc(world, entity, method, target, payload, None)
}

/// The input tick of a call sent now: the number of the fixed step it is
/// sent in, or of the last step when it is sent outside one. The scheduler
/// counts steps in 64 bits (`FixedTimestep::tick_count`, which C# reads as
/// `Time.FixedTickCount`); the tick is the low 32 bits of that count, and
/// ticks compare with wraparound as [`crate::prediction::InputSeq`]s. A
/// world without a fixed step schedule falls back to the step count in its
/// `TimeResource`, in the same order as `Time.FixedTickCount`.
pub(crate) fn input_tick(world: &World) -> u32 {
    let step = world
        .get_resource::<acacia_ecs::FixedTimestep>()
        .map(|fixed| fixed.tick_count)
        .or_else(|| {
            world
                .get_resource::<acacia_scripting_core::time::TimeResource>()
                .map(|time| time.fixed_tick_count)
        })
        .unwrap_or(0);
    step as u32
}

pub(crate) fn queue_reserved_rpc(
    world: &mut World,
    entity: Entity,
    method: u64,
    target: Option<RpcTarget>,
    payload: &[u8],
    permit: Option<RpcSendPermit>,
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
    let recipients =
        SendState::from_world(world, &bridge, entity).recipients(entity, method_info, target)?;
    if recipients.is_empty() {
        return Ok(());
    }
    if world.get_resource::<ScriptRpcOutbox>().is_none() {
        return Err(ScriptRpcError::PeerNotReady);
    }
    let permit = match permit {
        Some(permit) => permit,
        None => world
            .get_resource::<NetworkScriptCommands>()
            .ok_or(ScriptRpcError::CommandsUnavailable)?
            .rpc_budget
            .reserve(status.generation, payload.len())?,
    };
    let inbox = world.get_resource_mut::<ScriptRpcInbox>().unwrap();
    inbox.synchronize(status.generation, &bridge.peers());
    let sequence = inbox.allocate_sequence()?;
    let input_tick = input_tick(world);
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
    let permit = Arc::new(permit);
    let prediction_cancelled = if method_info.predict {
        Some(super::prediction::queue(
            world,
            super::prediction::PredictionRequest {
                entity,
                method: method_info,
                sequence,
                input_tick,
                payload: payload.to_vec(),
                upstream: recipients[0],
                permit: permit.clone(),
            },
        )?)
    } else {
        None
    };
    let outbox = world.get_resource_mut::<ScriptRpcOutbox>().unwrap();
    outbox.synchronize(status.generation);
    outbox.calls.push_back(PendingCall {
        _permit: permit,
        prediction_cancelled,
        entity,
        network_entity: identity.network_id,
        target,
        recipients,
        bytes,
    });
    Ok(())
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
        if pending
            .prediction_cancelled
            .as_ref()
            .is_some_and(|cancelled| cancelled.load(Ordering::Acquire))
        {
            continue;
        }
        if network_identity(world, pending.entity)
            .is_none_or(|identity| identity.network_id != pending.network_entity)
        {
            continue;
        }
        let state = SendState::from_world(world, &bridge, pending.entity);
        let recipients = std::mem::take(&mut pending.recipients);
        let mut remaining = Vec::new();
        for peer in recipients {
            if !state.peer_ready(peer) {
                continue;
            }
            if !state.still_targeted(peer, pending.entity, pending.target) {
                continue;
            }
            if pending.target.is_some() && !state.entity_visible(peer, pending.entity) {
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
            outbox.calls.push_back(pending);
        }
    }
    world.insert_resource(outbox);
}
