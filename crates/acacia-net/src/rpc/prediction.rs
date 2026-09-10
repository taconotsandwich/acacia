use acacia_ecs::{Entity, Resource, World};
use acacia_scripting_core::{script_commands::DeferredWorldScope, time::TimeResource};
use std::collections::BTreeMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

use super::{
    budget::RpcSendPermit, ScriptRpcContext, ScriptRpcError, ScriptRpcInvocation, ScriptRpcMethod,
    ScriptRpcPhase,
};
use crate::core::net::ConnectionId;
use crate::prediction::{InputBuffer, InputFrame, InputSeq};
use crate::replication::{
    network_identity, network_input_ack, EcsIrReplicationStatus, EcsIrScriptKey,
    EcsIrSnapshotBatch, NetworkEntityId, ReplicationBridgeRole, ReplicationBridgeSession,
};

use crate::replication::script_state::ScriptState;

struct Input {
    invocation: ScriptRpcInvocation,
    timing: TimeResource,
    _permit: Arc<RpcSendPermit>,
    cancelled: Arc<AtomicBool>,
    applied: bool,
    ever_applied: bool,
}

struct Attachment {
    entity: Entity,
    script: u64,
    attachment: u64,
    network: NetworkEntityId,
    owner: ConnectionId,
    upstream: ConnectionId,
    generation: u64,
    acknowledged: Option<InputSeq>,
    inputs: InputBuffer<Input>,
    authoritative: ScriptState,
}

impl Attachment {
    fn valid(&self, world: &World) -> bool {
        let Some(bridge) = world.get_resource::<ReplicationBridgeSession>() else {
            return false;
        };
        let session = bridge.status();
        session.role == ReplicationBridgeRole::Client
            && session.generation == self.generation
            && session.local_client_id == Some(self.owner)
            && world
                .get_resource::<EcsIrReplicationStatus>()
                .is_some_and(|status| status.current_peer_ready(&bridge, self.upstream))
            && network_identity(world, self.entity).is_some_and(|identity| {
                identity.network_id == self.network && identity.owner == Some(self.owner)
            })
            && super::dispatch::attachment_identity(world, self.entity, self.script)
                == Some(self.attachment)
    }

    fn cancel(&self, world: &mut World, restore: bool) {
        if restore {
            if let Ok(mut current) = ScriptState::capture(world, self.entity, self.script) {
                if current.keep_predicted(&self.authoritative).is_ok() {
                    if let Err(error) = current.apply(world) {
                        tracing::warn!(%error, "could not restore cancelled prediction");
                    }
                }
            }
        }
        for frame in self.inputs.iter() {
            frame.input.cancelled.store(true, Ordering::Release);
        }
    }
}

#[derive(Default)]
pub(crate) struct ScriptPrediction {
    attachments: BTreeMap<(Entity, u64), Attachment>,
}
impl Resource for ScriptPrediction {}

pub(crate) struct PredictionRequest {
    pub entity: Entity,
    pub method: ScriptRpcMethod,
    pub sequence: u64,
    pub input_tick: u32,
    pub payload: Vec<u8>,
    pub upstream: ConnectionId,
    pub permit: Arc<RpcSendPermit>,
}

pub(crate) fn queue(
    world: &mut World,
    request: PredictionRequest,
) -> Result<Arc<AtomicBool>, ScriptRpcError> {
    let PredictionRequest {
        entity,
        method,
        sequence,
        input_tick,
        payload,
        upstream,
        permit,
    } = request;
    let session = world
        .get_resource::<ReplicationBridgeSession>()
        .ok_or(ScriptRpcError::PeerNotReady)?
        .status();
    let identity = network_identity(world, entity).ok_or(ScriptRpcError::UnknownEntity)?;
    let owner = session.local_client_id.ok_or(ScriptRpcError::NotOwner)?;
    if session.role != ReplicationBridgeRole::Client || identity.owner != Some(owner) {
        return Err(ScriptRpcError::NotOwner);
    }
    let attachment = super::dispatch::attachment_identity(world, entity, method.script_type)
        .ok_or(ScriptRpcError::UnknownEntity)?;
    let fields = ScriptState::capture(world, entity, method.script_type)
        .map_err(|_| ScriptRpcError::UnknownEntity)?;
    if !fields.bounded() {
        return Err(ScriptRpcError::Capacity);
    }
    if !fields.has_predicted_fields() {
        return Err(ScriptRpcError::InvalidMethod);
    }
    let timing = world
        .get_resource::<TimeResource>()
        .map_or_else(TimeResource::default, |time| *time);
    let acknowledged = network_input_ack(world, entity, method.script_type).map(|ack| ack.sequence);
    let mut predictions = world
        .remove_resource::<ScriptPrediction>()
        .ok_or(ScriptRpcError::CommandsUnavailable)?;
    let key = (entity, method.script_type);
    if predictions
        .attachments
        .get(&key)
        .is_some_and(|state| !state.valid(world))
    {
        predictions
            .attachments
            .remove(&key)
            .unwrap()
            .cancel(world, true);
    }
    let state = predictions
        .attachments
        .entry(key)
        .or_insert_with(|| Attachment {
            entity,
            script: method.script_type,
            attachment,
            network: identity.network_id,
            owner,
            upstream,
            generation: session.generation,
            acknowledged,
            authoritative: fields,
            inputs: InputBuffer::with_capacity(super::budget::MAX_OUTBOUND_CALLS),
        });
    let seq = InputSeq(input_tick);
    let previous = state.inputs.last_seq().or(state.acknowledged);
    let result = if previous.is_some_and(|previous| !seq.after(previous)) {
        Err(ScriptRpcError::Replay)
    } else if state.inputs.len() == state.inputs.capacity() {
        Err(ScriptRpcError::Capacity)
    } else {
        let cancelled = Arc::new(AtomicBool::new(false));
        state.inputs.push(InputFrame {
            seq,
            input: Input {
                invocation: ScriptRpcInvocation {
                    attachment_identity: Some(attachment),
                    context: ScriptRpcContext {
                        phase: ScriptRpcPhase::Prediction,
                        sender: owner,
                        entity,
                        network_entity: identity.network_id,
                        sequence,
                        input_tick,
                        received_frame: timing.frame_count,
                    },
                    method,
                    payload,
                },
                timing,
                _permit: permit,
                cancelled: cancelled.clone(),
                applied: false,
                ever_applied: false,
            },
        });
        Ok(cancelled)
    };
    world.insert_resource(predictions);
    result
}

pub(crate) fn applied_snapshot(world: &mut World, peer: ConnectionId, batch: &EcsIrSnapshotBatch) {
    let Some(mut predictions) = world.remove_resource::<ScriptPrediction>() else {
        return;
    };
    predictions.attachments.retain(|_, state| {
        if state.upstream != peer {
            return true;
        }
        let key =
            EcsIrScriptKey::new(state.network, state.script).expect("live prediction identity");
        let replaced = batch.scripts().iter().any(|bytes| {
            let snapshot = crate::replication::script::decode_script_snapshot(bytes)
                .expect("committed snapshot was validated");
            snapshot.entity() == state.network && snapshot.script_type_id() == state.script
        });
        let removed = batch.despawns().binary_search(&state.network).is_ok()
            || batch.removed_scripts().binary_search(&key).is_ok()
            || batch
                .owners()
                .iter()
                .any(|owner| owner.entity() == state.network && owner.owner() != Some(state.owner));
        if removed {
            state.cancel(world, !replaced);
            return false;
        }
        if !replaced {
            return true;
        }
        let ack = batch
            .input_acks()
            .iter()
            .find(|ack| ack.key() == key)
            .map(|ack| ack.sequence());
        if state.acknowledged.is_some() && ack.is_none() {
            state.cancel(world, false);
            return false;
        }
        if let Some(ack) = ack {
            state.inputs.drop_up_to(ack);
            state.acknowledged = Some(ack);
        }
        if let Ok(authoritative) = ScriptState::capture(world, state.entity, state.script) {
            state.authoritative = authoritative;
        } else {
            state.cancel(world, false);
            return false;
        }
        for frame in state.inputs.iter_mut() {
            frame.input.applied = false;
        }
        !state.inputs.is_empty()
    });
    world.insert_resource(predictions);
}

pub(crate) fn run(world: &mut World) {
    let Some(mut predictions) = world.remove_resource::<ScriptPrediction>() else {
        return;
    };
    predictions.attachments.retain(|_, state| {
        if !state.valid(world) {
            state.cancel(world, true);
            return false;
        }
        let completed = state.inputs.iter_mut().all(|frame| {
            if frame.input.applied {
                return true;
            }
            let input = &mut frame.input;
            if world
                .get_resource::<super::ScriptRpcInbox>()
                .and_then(|inbox| inbox.method(input.invocation.method.id))
                != Some(input.invocation.method)
            {
                return false;
            }
            input.invocation.context.phase = if input.ever_applied {
                ScriptRpcPhase::Replay
            } else {
                ScriptRpcPhase::Prediction
            };
            if let Err(error) = simulate(world, input) {
                tracing::warn!(%error, "client script prediction failed");
                return false;
            }
            input.applied = true;
            input.ever_applied = true;
            true
        });
        if !completed {
            state.cancel(world, true);
            return false;
        }
        !state.inputs.is_empty()
    });
    world.insert_resource(predictions);
}

fn simulate(world: &mut World, input: &Input) -> Result<(), String> {
    let context = input.invocation.context;
    let mut before =
        ScriptState::capture(world, context.entity, input.invocation.method.script_type)?;
    let current_time = world.remove_resource::<TimeResource>();
    world.insert_resource(input.timing);
    let completed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut scope = DeferredWorldScope::enter(world);
        super::dispatch::dispatch_local(scope.world(), &input.invocation)
    }));
    world.remove_resource::<TimeResource>();
    if let Some(time) = current_time {
        world.insert_resource(time);
    }
    if matches!(completed, Ok(true)) {
        let after =
            ScriptState::capture(world, context.entity, input.invocation.method.script_type)?;
        if !after.bounded() {
            before.apply(world)?;
            return Err("predicted script state exceeds the storage limit".into());
        }
        before.keep_predicted(&after)?;
    }
    before.apply(world)?;
    match completed {
        Ok(true) => Ok(()),
        Ok(false) => Err("script input callback failed".into()),
        Err(error) => std::panic::resume_unwind(error),
    }
}
