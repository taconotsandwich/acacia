#[cfg(any(feature = "native-script-replication", feature = "script-bridge"))]
use acacia_core::Entity;
use acacia_core::Resource;
#[cfg(any(feature = "native-script-replication", feature = "script-bridge"))]
use acacia_scripting_core::script_commands::{is_deferred, push_world_command};

#[cfg(any(feature = "native-script-replication", feature = "script-bridge"))]
use crate::core::net::ConnectionId;

#[cfg(any(feature = "native-script-replication", feature = "script-bridge"))]
use super::{
    NetworkIdentityError, ReplicationBridgeSession, disconnect_network_peer, set_network_owner,
};

/// Host entrypoints into the existing script command queue, shared by both scripting languages.
#[cfg_attr(
    not(any(feature = "native-script-replication", feature = "script-bridge")),
    derive(Default)
)]
pub struct NetworkScriptCommands {
    pub(crate) rpc_budget: crate::rpc::budget::RpcSendBudget,
    #[cfg(any(feature = "native-script-replication", feature = "script-bridge"))]
    set_owner: fn(Entity, Option<ConnectionId>, u64) -> Result<(), NetworkIdentityError>,
    #[cfg(any(feature = "native-script-replication", feature = "script-bridge"))]
    disconnect: fn(ConnectionId, u64) -> Result<(), NetworkIdentityError>,
    #[cfg(any(feature = "native-script-replication", feature = "script-bridge"))]
    send_rpc:
        fn(crate::rpc::script_commands::ScriptRpcRequest) -> Result<(), crate::rpc::ScriptRpcError>,
}

impl Resource for NetworkScriptCommands {}

#[cfg(any(feature = "native-script-replication", feature = "script-bridge"))]
impl Default for NetworkScriptCommands {
    fn default() -> Self {
        Self {
            rpc_budget: Default::default(),
            #[cfg(any(feature = "native-script-replication", feature = "script-bridge"))]
            set_owner: enqueue_owner_change,
            #[cfg(any(feature = "native-script-replication", feature = "script-bridge"))]
            disconnect: enqueue_disconnect,
            #[cfg(any(feature = "native-script-replication", feature = "script-bridge"))]
            send_rpc: crate::rpc::script_commands::enqueue_rpc,
        }
    }
}

#[cfg(any(feature = "native-script-replication", feature = "script-bridge"))]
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

#[cfg(any(feature = "native-script-replication", feature = "script-bridge"))]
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

#[cfg(any(feature = "native-script-replication", feature = "script-bridge"))]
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
