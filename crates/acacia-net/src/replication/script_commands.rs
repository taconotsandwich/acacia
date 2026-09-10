use acacia_core::{Entity, Resource};
use acacia_scripting_core::script_commands::{is_deferred, push_world_command};

use crate::core::net::ConnectionId;

use super::{set_network_owner, NetworkIdentityError, ReplicationBridgeSession};

/// Host entrypoints into the existing script command queue, shared by both scripting languages.
pub struct NetworkScriptCommands {
    pub(crate) rpc_budget: crate::rpc::budget::RpcSendBudget,
    set_owner: fn(Entity, Option<ConnectionId>, u64) -> Result<(), NetworkIdentityError>,
    send_rpc:
        fn(crate::rpc::script_commands::ScriptRpcRequest) -> Result<(), crate::rpc::ScriptRpcError>,
}

impl Resource for NetworkScriptCommands {}

impl Default for NetworkScriptCommands {
    fn default() -> Self {
        Self {
            rpc_budget: Default::default(),
            set_owner: enqueue_owner_change,
            send_rpc: crate::rpc::script_commands::enqueue_rpc,
        }
    }
}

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
}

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
