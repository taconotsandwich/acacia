#[cfg(any(feature = "native-script-replication", feature = "ffi"))]
use acacia_core::Entity;
use acacia_core::Resource;
#[cfg(any(feature = "native-script-replication", feature = "ffi"))]
use acacia_scripting_core::script_commands::{is_deferred, push_world_command};

#[cfg(any(feature = "native-script-replication", feature = "ffi"))]
use crate::core::net::ConnectionId;

#[cfg(any(feature = "native-script-replication", feature = "ffi"))]
use super::{
    disconnect_network_peer, set_network_owner, NetworkIdentityError, ReplicationBridgeSession,
};

/// Host entrypoints into the existing script command queue, shared by both scripting languages.
#[cfg_attr(
    not(any(feature = "native-script-replication", feature = "ffi")),
    derive(Default)
)]
pub struct NetworkScriptCommands {
    pub(crate) rpc_budget: crate::rpc::budget::RpcSendBudget,
    #[cfg(any(feature = "native-script-replication", feature = "ffi"))]
    set_owner: fn(Entity, Option<ConnectionId>, u64) -> Result<(), NetworkIdentityError>,
    #[cfg(any(feature = "native-script-replication", feature = "ffi"))]
    disconnect: fn(ConnectionId, u64) -> Result<(), NetworkIdentityError>,
    #[cfg(any(feature = "native-script-replication", feature = "ffi"))]
    send_rpc:
        fn(crate::rpc::script_commands::ScriptRpcRequest) -> Result<(), crate::rpc::ScriptRpcError>,
}

impl Resource for NetworkScriptCommands {}

#[cfg(any(feature = "native-script-replication", feature = "ffi"))]
impl Default for NetworkScriptCommands {
    fn default() -> Self {
        Self {
            rpc_budget: Default::default(),
            #[cfg(any(feature = "native-script-replication", feature = "ffi"))]
            set_owner: enqueue_owner_change,
            #[cfg(any(feature = "native-script-replication", feature = "ffi"))]
            disconnect: enqueue_disconnect,
            #[cfg(any(feature = "native-script-replication", feature = "ffi"))]
            send_rpc: crate::rpc::script_commands::enqueue_rpc,
        }
    }
}

#[cfg(any(feature = "native-script-replication", feature = "ffi"))]
impl NetworkScriptCommands {
    pub(crate) fn send_rpc(
        &self,
        mut request: crate::rpc::script_commands::ScriptRpcRequest,
    ) -> Result<(), crate::rpc::ScriptRpcError> {
        request.permit = Some(
            self.rpc_budget
                .reserve(request.generation, request.payload.len())?,
        );
        (self.send_rpc)(request)
    }

    pub(crate) fn set_owner(
        &self,
        entity: Entity,
        owner: Option<ConnectionId>,
        generation: u64,
    ) -> Result<(), NetworkIdentityError> {
        (self.set_owner)(entity, owner, generation)
    }

    pub(crate) fn disconnect(
        &self,
        peer: ConnectionId,
        generation: u64,
    ) -> Result<(), NetworkIdentityError> {
        (self.disconnect)(peer, generation)
    }
}

#[cfg(any(feature = "native-script-replication", feature = "ffi"))]
pub(crate) fn enqueue_owner_change(
    entity: Entity,
    owner: Option<ConnectionId>,
    generation: u64,
) -> Result<(), NetworkIdentityError> {
    if !is_deferred() {
        return Err(NetworkIdentityError::CommandsUnavailable);
    }
    push_world_command(move |world| {
        if world
            .get_resource::<ReplicationBridgeSession>()
            .is_none_or(|bridge| bridge.status().generation != generation)
        {
            return;
        }
        if let Err(error) = set_network_owner(world, entity, owner) {
            tracing::debug!(?entity, ?owner, %error, "discarded invalid deferred ownership change");
        }
    });
    Ok(())
}

#[cfg(any(feature = "native-script-replication", feature = "ffi"))]
pub(crate) fn enqueue_disconnect(
    peer: ConnectionId,
    generation: u64,
) -> Result<(), NetworkIdentityError> {
    if !is_deferred() {
        return Err(NetworkIdentityError::CommandsUnavailable);
    }
    push_world_command(move |world| {
        if world
            .get_resource::<ReplicationBridgeSession>()
            .is_none_or(|bridge| bridge.status().generation != generation)
        {
            return;
        }
        if let Err(error) = disconnect_network_peer(world, peer) {
            tracing::debug!(?peer, %error, "discarded invalid deferred peer disconnect");
        }
    });
    Ok(())
}
