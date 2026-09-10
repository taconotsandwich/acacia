use acacia_ecs::{Entity, World};
use acacia_scripting_core::{
    script_commands::{is_deferred, push_world_command},
    ManagedScriptStore, ScriptTypeId,
};

use super::{entity_send::queue_reserved_rpc, RpcTarget, ScriptRpcError};
use crate::replication::ReplicationBridgeSession;

pub(crate) struct ScriptRpcRequest {
    pub permit: Option<super::budget::RpcSendPermit>,
    pub entity: Entity,
    pub method: u64,
    pub input_tick: u32,
    pub target: Option<RpcTarget>,
    pub payload: Vec<u8>,
    pub generation: u64,
    pub managed_attachment: Option<(ScriptTypeId, u64)>,
    #[cfg(feature = "native-script-replication")]
    pub native_attachment: Option<(ScriptTypeId, u64)>,
}

impl ScriptRpcRequest {
    pub(crate) fn apply(self, world: &mut World) -> Result<(), ScriptRpcError> {
        if world
            .get_resource::<ReplicationBridgeSession>()
            .is_none_or(|bridge| bridge.status().generation != self.generation)
        {
            return Err(ScriptRpcError::PeerNotReady);
        }
        #[cfg(feature = "native-script-replication")]
        if let Some((script_type, attachment)) = self.native_attachment {
            if super::dispatch::attachment_identity(world, self.entity, script_type.0)
                != Some(attachment)
                || world
                    .get_resource::<super::ScriptRpcInbox>()
                    .and_then(|inbox| inbox.method(self.method))
                    .is_none_or(|method| method.script_type != script_type.0)
            {
                return Err(ScriptRpcError::UnknownEntity);
            }
        }
        if let Some((script_type, attachment)) = self.managed_attachment {
            if world
                .get_resource::<ManagedScriptStore>()
                .and_then(|store| {
                    store.get(self.entity, script_type).map(|entry| {
                        entry.slot().gc_handle != 0 && entry.attachment_identity() == attachment
                    })
                })
                != Some(true)
                || world
                    .get_resource::<super::ScriptRpcInbox>()
                    .and_then(|inbox| inbox.method(self.method))
                    .is_none_or(|method| method.script_type != script_type.0)
            {
                return Err(ScriptRpcError::UnknownEntity);
            }
        }
        queue_reserved_rpc(
            world,
            self.entity,
            self.method,
            self.input_tick,
            self.target,
            &self.payload,
            self.permit,
        )
    }
}

pub(crate) fn enqueue_rpc(request: ScriptRpcRequest) -> Result<(), ScriptRpcError> {
    if !is_deferred() {
        return Err(ScriptRpcError::CommandsUnavailable);
    }
    push_world_command(move |world| {
        if let Err(error) = request.apply(world) {
            tracing::debug!(%error, "discarded invalid deferred script RPC");
        }
    });
    Ok(())
}
