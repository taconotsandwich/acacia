use acacia_core::Entity;
use acacia_ecs::World;

use crate::authority::NetworkOwner;
use crate::core::net::ConnectionId;

use super::{
    NetworkEntityId, NetworkEntityMappings, NetworkEntityRegistry, ReplicationBridgeRole,
    ReplicationBridgeSession,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NetworkIdentity {
    pub network_id: NetworkEntityId,
    pub owner: Option<ConnectionId>,
}

pub trait NetworkScriptExt {
    fn acknowledge_network_input(&self) -> Result<(), crate::rpc::ScriptRpcError>;
    #[cfg(feature = "native-script-replication")]
    fn network_input_ack<T: acacia_ecs::Component + acacia_script_rs::rpc::ScriptRpcMethods>(
        &self,
    ) -> Option<super::NetworkInputAck>;
    fn network_time(&self, peer: ConnectionId) -> Option<super::NetworkTime>;
    fn network_identity(&self, entity: Entity) -> Option<NetworkIdentity>;
    fn network_entity(&self, id: NetworkEntityId) -> Option<Entity>;
    fn network_peer_ready(&self, peer: ConnectionId) -> bool;
    fn set_network_owner(
        &self,
        entity: Entity,
        owner: Option<ConnectionId>,
    ) -> Result<(), NetworkIdentityError>;
}

#[cfg(feature = "native-script-replication")]
impl NetworkScriptExt for acacia_script_rs::ScriptCtx<'_> {
    fn acknowledge_network_input(&self) -> Result<(), crate::rpc::ScriptRpcError> {
        self.resource::<crate::rpc::ScriptRpcExecution>()
            .ok_or(crate::rpc::ScriptRpcError::CommandsUnavailable)?
            .acknowledge()
    }

    fn network_input_ack<T: acacia_ecs::Component + acacia_script_rs::rpc::ScriptRpcMethods>(
        &self,
    ) -> Option<super::NetworkInputAck> {
        if !self.has::<T>() {
            return None;
        }
        let script_type = T::RPC_METHODS.first()?.script_type;
        let entity = self.entity();
        let component = self
            .resource::<super::script::NativeScriptReplication>()?
            .registry
            .get(acacia_scripting_core::ScriptTypeId(script_type))?
            .component_type_id()?;
        let attachment = self
            .resource::<acacia_script_rs::lifecycle::NativeScriptStates>()?
            .attachment_identity(entity, component);
        self.resource::<super::ScriptInputProgress>()?.read(
            self.resource::<ReplicationBridgeSession>().as_deref()?,
            self.resource::<super::EcsIrReplicationStatus>()
                .as_deref()?,
            self.network_identity(entity)?,
            script_type,
            attachment.map(|attachment| (entity, attachment)),
        )
    }

    fn network_time(&self, peer: ConnectionId) -> Option<super::NetworkTime> {
        super::network_clock::read_network_time(
            self.resource::<ReplicationBridgeSession>().as_deref()?,
            self.resource::<super::EcsIrReplicationStatus>().as_deref(),
            self.resource::<super::NetworkClock>().as_deref(),
            self.resource::<acacia_scripting_core::time::TimeResource>()
                .as_deref(),
            peer,
        )
    }

    fn network_entity(&self, id: NetworkEntityId) -> Option<Entity> {
        super::lookup::resolve_id(
            self.resource::<NetworkEntityRegistry>().as_deref(),
            self.resource::<NetworkEntityMappings>().as_deref(),
            id,
        )
        .filter(|entity| self.is_alive(*entity))
    }

    fn set_network_owner(
        &self,
        entity: Entity,
        owner: Option<ConnectionId>,
    ) -> Result<(), NetworkIdentityError> {
        let generation = validate_owner_change(
            self.is_alive(entity),
            self.resource::<ReplicationBridgeSession>().as_deref(),
            owner,
        )?;
        self.resource::<super::NetworkScriptCommands>()
            .ok_or(NetworkIdentityError::CommandsUnavailable)?
            .set_owner(entity, owner, generation)
    }

    fn network_peer_ready(&self, peer: ConnectionId) -> bool {
        self.resource::<ReplicationBridgeSession>()
            .is_some_and(|bridge| {
                self.resource::<super::EcsIrReplicationStatus>()
                    .is_some_and(|status| status.current_peer_ready(&bridge, peer))
            })
    }

    fn network_identity(&self, entity: Entity) -> Option<NetworkIdentity> {
        if !self.is_alive(entity) {
            return None;
        }
        let network_id = self
            .resource::<NetworkEntityRegistry>()
            .and_then(|registry| registry.id_for(entity))
            .or_else(|| {
                self.resource::<NetworkEntityMappings>()
                    .and_then(|mappings| mappings.inbound_identity(entity).map(|(_, id)| id))
            })?;
        Some(NetworkIdentity {
            network_id,
            owner: self.get_on::<NetworkOwner>(entity).map(|owner| owner.0),
        })
    }
}

pub fn network_identity(world: &World, entity: Entity) -> Option<NetworkIdentity> {
    if !world.is_alive(entity) {
        return None;
    }
    let network_id = world
        .get_resource::<NetworkEntityRegistry>()
        .and_then(|registry| registry.id_for(entity))
        .or_else(|| {
            world
                .get_resource::<NetworkEntityMappings>()
                .and_then(|mappings| mappings.inbound_identity(entity).map(|(_, id)| id))
        })?;
    Some(NetworkIdentity {
        network_id,
        owner: world
            .get_component::<NetworkOwner>(entity)
            .map(|owner| owner.0),
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum NetworkIdentityError {
    #[error("network ownership can only be changed by the active authority")]
    NotAuthority,
    #[error("entity is not alive")]
    EntityDead,
    #[error("owner is not a connected client")]
    OwnerNotConnected,
    #[error("network script commands require an active host script scope")]
    CommandsUnavailable,
}

/// Set authority-side ownership, including before a new node's first replication emission.
pub fn set_network_owner(
    world: &mut World,
    entity: Entity,
    owner: Option<ConnectionId>,
) -> Result<(), NetworkIdentityError> {
    validate_world_owner_change(world, entity, owner)?;
    let previous = world
        .get_component::<NetworkOwner>(entity)
        .map(|owner| owner.0);
    if previous != owner {
        if let Some(progress) = world.get_resource_mut::<super::ScriptInputProgress>() {
            progress.clear_entity(entity);
        }
    }
    if let Some(owner) = owner {
        world.register_component::<NetworkOwner>("NetworkOwner");
        world.add_component(entity, NetworkOwner(owner));
    } else {
        world.remove_component::<NetworkOwner>(entity);
    }
    Ok(())
}

pub(crate) fn validate_world_owner_change(
    world: &World,
    entity: Entity,
    owner: Option<ConnectionId>,
) -> Result<u64, NetworkIdentityError> {
    validate_owner_change(
        world.is_alive(entity),
        world.get_resource::<ReplicationBridgeSession>().as_deref(),
        owner,
    )
}

fn validate_owner_change(
    alive: bool,
    bridge: Option<&ReplicationBridgeSession>,
    owner: Option<ConnectionId>,
) -> Result<u64, NetworkIdentityError> {
    let bridge = bridge.ok_or(NetworkIdentityError::NotAuthority)?;
    if !matches!(
        bridge.status().role,
        ReplicationBridgeRole::Server | ReplicationBridgeRole::Host
    ) {
        return Err(NetworkIdentityError::NotAuthority);
    }
    if !alive {
        return Err(NetworkIdentityError::EntityDead);
    }
    if owner.is_some_and(|owner| owner.0 == 0 || !bridge.peers().contains(&owner)) {
        return Err(NetworkIdentityError::OwnerNotConnected);
    }
    Ok(bridge.status().generation)
}
