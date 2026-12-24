use super::{RpcContext, ScriptRpcDirection, ScriptRpcError, ScriptRpcInvocation, ScriptRpcMethod};
use crate::core::net::SessionRole;
use crate::prediction::InputSeq;
use crate::replication::input_progress::{AcceptedInput, ScriptInputProgress};
use crate::replication::wire::NetworkScriptKey;
use crate::replication::{ReplicationBridgeSession, network_identity};
use acacia_core::Resource;
use acacia_ecs::World;

#[cfg(any(feature = "native-script-replication", feature = "script-bridge"))]
thread_local! {
    static ACKNOWLEDGED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(any(feature = "native-script-replication", feature = "script-bridge"))]
pub(super) struct InputAcknowledgmentScope(bool);

#[cfg(any(feature = "native-script-replication", feature = "script-bridge"))]
impl InputAcknowledgmentScope {
    pub(super) fn enter() -> Self {
        Self(ACKNOWLEDGED.replace(false))
    }
}

#[cfg(any(feature = "native-script-replication", feature = "script-bridge"))]
impl Drop for InputAcknowledgmentScope {
    fn drop(&mut self) {
        ACKNOWLEDGED.set(self.0);
    }
}

/// Host-owned context for acknowledging an input from the currently executing RPC.
#[derive(Clone, Copy)]
pub struct ScriptRpcExecution {
    context: RpcContext,
    method: ScriptRpcMethod,
    attachment: Option<u64>,
    generation: u64,
    /// Whether the server takes this call's input, checked when the call
    /// starts. The callback sees that world until it commits, because its
    /// own writes wait in the command queue until then.
    pub(super) input: Result<(), ScriptRpcError>,
}

impl Resource for ScriptRpcExecution {}

impl ScriptRpcExecution {
    pub(crate) fn new(world: &World, invocation: &ScriptRpcInvocation) -> Self {
        let execution = Self {
            context: invocation.context,
            method: invocation.method,
            attachment: super::dispatch::attachment_identity(
                world,
                invocation.context.entity,
                invocation.method.script_type,
            ),
            generation: world
                .get_resource::<ReplicationBridgeSession>()
                .map_or(0, |bridge| bridge.status().generation),
            input: Ok(()),
        };
        Self {
            input: execution.validate(world),
            ..execution
        }
    }

    /// Acknowledge the caller's InputTick after this callback commits successfully.
    /// InputTick must advance once per simulated input for this script attachment;
    /// an acknowledgment the server would discard returns its reason here.
    #[cfg(any(feature = "native-script-replication", feature = "script-bridge"))]
    pub(crate) fn acknowledge(self) -> Result<(), ScriptRpcError> {
        self.input?;
        if !acacia_scripting_core::script_commands::is_deferred() {
            return Err(ScriptRpcError::CommandsUnavailable);
        }
        if ACKNOWLEDGED.replace(true) {
            return Err(ScriptRpcError::Replay);
        }
        acacia_scripting_core::script_commands::push_world_command(move |world| {
            if let Err(error) = self.apply(world) {
                tracing::debug!(%error, "discarded invalid input acknowledgment");
            }
        });
        Ok(())
    }

    pub(crate) fn validate(self, world: &World) -> Result<(), ScriptRpcError> {
        if self.context.phase != super::RpcPhase::Authority
            || self.method.direction != ScriptRpcDirection::Server
            || !self.method.require_owner
        {
            return Err(ScriptRpcError::NotOwner);
        }
        if self.attachment.is_none() {
            return Err(ScriptRpcError::UnknownEntity);
        }
        let bridge = world
            .get_resource::<ReplicationBridgeSession>()
            .ok_or(ScriptRpcError::PeerNotReady)?;
        let session = bridge.status();
        if session.generation != self.generation
            || !matches!(session.role, SessionRole::Server | SessionRole::Host)
            || !bridge.peers().contains(&self.context.sender)
        {
            return Err(ScriptRpcError::PeerNotReady);
        }
        drop(bridge);
        let identity = network_identity(world, self.context.entity).ok_or(ScriptRpcError::UnknownEntity)?;
        let Some(network_entity) = identity.network_entity_id() else {
            return Err(ScriptRpcError::NotOwner);
        };
        if network_entity != self.context.network_entity || identity.owner != Some(self.context.sender) {
            return Err(ScriptRpcError::NotOwner);
        }
        if super::dispatch::attachment_identity(world, self.context.entity, self.method.script_type) != self.attachment
        {
            return Err(ScriptRpcError::UnknownEntity);
        }
        let key = NetworkScriptKey::new(network_entity, self.method.script_type)
            .map_err(|_| ScriptRpcError::UnknownMethod)?;
        let progress = world
            .get_resource::<ScriptInputProgress>()
            .ok_or(ScriptRpcError::CommandsUnavailable)?;
        let sequence = InputSeq(self.context.input_tick);
        if let Some(previous) = progress.server.get(&key) {
            if previous.generation == self.generation
                && previous.owner == self.context.sender
                && previous.attachment == self.attachment.unwrap()
                && !sequence.after(previous.sequence)
            {
                return Err(ScriptRpcError::Replay);
            }
        } else if progress.server.len() >= crate::replication::MAX_REPLICATION_SERVER_SCRIPTS {
            return Err(ScriptRpcError::Capacity);
        }
        Ok(())
    }

    pub(crate) fn apply(self, world: &mut World) -> Result<(), ScriptRpcError> {
        self.validate(world)?;
        let key = NetworkScriptKey::new(self.context.network_entity, self.method.script_type)
            .map_err(|_| ScriptRpcError::UnknownMethod)?;
        let sequence = InputSeq(self.context.input_tick);
        let mut progress = world
            .get_resource_mut::<ScriptInputProgress>()
            .ok_or(ScriptRpcError::CommandsUnavailable)?;
        progress.server.insert(
            key,
            AcceptedInput {
                entity: self.context.entity,
                attachment: self.attachment.unwrap(),
                generation: self.generation,
                owner: self.context.sender,
                sequence,
            },
        );
        Ok(())
    }
}
