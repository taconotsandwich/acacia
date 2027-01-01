use acacia_core::Entity;
use acacia_ecs::World;

use crate::authority::NetworkOwner;
use crate::core::error::NetError;
use crate::core::net::{ConnectionId, NetSession};

use super::{NetworkEntityId, NetworkEntityMappings, NetworkEntityRegistry, ReplicationBridgeSession};
use crate::core::net::SessionRole;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct NetworkIdentity {
    pub network_id: u64,
    pub owner: Option<ConnectionId>,
}

impl NetworkIdentity {
    pub(crate) fn network_entity_id(self) -> Option<NetworkEntityId> {
        NetworkEntityId::new(self.network_id)
    }
}

mod sealed {
    pub trait Sealed {}

    #[cfg(feature = "native-script-replication")]
    impl Sealed for acacia_script_host::ctx::ScriptCtx<'_> {}
}

/// What a script asks of the network about its entity and its peers. Only the
/// engine implements it.
pub trait NetworkScriptExt: sealed::Sealed {
    fn acknowledge_network_input(&self) -> Result<(), NetError>;
    #[cfg(feature = "native-script-replication")]
    fn network_input_ack<T: acacia_ecs::Component>(&self) -> Option<super::NetworkInputAck>;
    fn network_time(&self, peer: ConnectionId) -> Option<super::NetworkTime>;
    fn network_identity(&self, entity: Entity) -> Option<NetworkIdentity>;
    fn network_entity(&self, id: u64) -> Option<Entity>;
    fn network_peer_ready(&self, peer: ConnectionId) -> bool;
    fn set_network_owner(&self, entity: Entity, owner: Option<ConnectionId>) -> Result<(), NetError>;
    fn disconnect_network_peer(&self, peer: ConnectionId) -> Result<(), NetError>;
}

#[cfg(feature = "native-script-replication")]
impl NetworkScriptExt for acacia_script_host::ctx::ScriptCtx<'_> {
    fn acknowledge_network_input(&self) -> Result<(), NetError> {
        self.resource::<crate::rpc::ScriptRpcExecution>()
            .ok_or(crate::rpc::ScriptRpcError::CommandsUnavailable)
            .and_then(|execution| execution.acknowledge())
            .map_err(crate::rpc::ScriptRpcError::into_net_error)
    }

    fn network_input_ack<T: acacia_ecs::Component>(&self) -> Option<super::NetworkInputAck> {
        if !self.has::<T>() {
            return None;
        }
        let script_type = crate::rpc::generated::script_type_id(T::name());
        let entity = self.entity();
        let component = self
            .resource::<super::script::NativeScriptReplication>()?
            .registry
            .get(acacia_scripting_core::ScriptTypeId::from_raw_unchecked(script_type))?
            .component_type_id()?;
        let attachment = self
            .resource::<acacia_script_host::lifecycle::NativeScriptStates>()?
            .attachment_identity(entity, component);
        self.resource::<super::ScriptInputProgress>()?.read(
            self.resource::<ReplicationBridgeSession>().as_deref()?,
            self.resource::<super::ReplicationStatus>().as_deref()?,
            self.network_identity(entity)?,
            script_type,
            attachment.map(|attachment| (entity, attachment)),
        )
    }

    fn network_time(&self, peer: ConnectionId) -> Option<super::NetworkTime> {
        super::network_clock::read_network_time(
            self.resource::<ReplicationBridgeSession>().as_deref()?,
            self.resource::<super::ReplicationStatus>().as_deref(),
            self.resource::<super::NetworkClock>().as_deref(),
            self.resource::<acacia_app::Time>().as_deref(),
            peer,
        )
    }

    fn network_entity(&self, id: u64) -> Option<Entity> {
        let id = NetworkEntityId::new(id)?;
        super::lookup::resolve_id(
            self.resource::<NetworkEntityRegistry>().as_deref(),
            self.resource::<NetworkEntityMappings>().as_deref(),
            id,
        )
        .filter(|entity| self.is_alive(*entity))
    }

    fn set_network_owner(&self, entity: Entity, owner: Option<ConnectionId>) -> Result<(), NetError> {
        let generation = validate_owner_change(
            self.is_alive(entity),
            self.resource::<ReplicationBridgeSession>().as_deref(),
            owner,
        )
        .map_err(NetworkIdentityError::into_net_error)?;
        self.resource::<super::NetworkScriptCommands>()
            .ok_or(NetworkIdentityError::CommandsUnavailable)
            .and_then(|commands| commands.set_owner(entity, owner, generation))
            .map_err(NetworkIdentityError::into_net_error)
    }

    fn disconnect_network_peer(&self, peer: ConnectionId) -> Result<(), NetError> {
        let (generation, connected) =
            validate_peer_disconnect(self.resource::<ReplicationBridgeSession>().as_deref(), peer)
                .map_err(NetworkIdentityError::into_net_error)?;
        if !connected {
            return Ok(());
        }
        self.resource::<super::NetworkScriptCommands>()
            .ok_or(NetworkIdentityError::CommandsUnavailable)
            .and_then(|commands| commands.disconnect(peer, generation))
            .map_err(NetworkIdentityError::into_net_error)
    }

    fn network_peer_ready(&self, peer: ConnectionId) -> bool {
        self.resource::<ReplicationBridgeSession>().is_some_and(|bridge| {
            self.resource::<super::ReplicationStatus>()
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
            network_id: network_id.value(),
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
        network_id: network_id.value(),
        owner: world.get_component::<NetworkOwner>(entity).map(|owner| owner.0),
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum NetworkIdentityError {
    #[error("only the active network authority can change ownership or disconnect peers")]
    NotAuthority,
    #[error("entity is not alive")]
    EntityDead,
    #[error("owner is not a connected client")]
    OwnerNotConnected,
    #[error("network script commands require an active host script scope")]
    CommandsUnavailable,
}

#[cfg(feature = "native-script-replication")]
impl NetworkIdentityError {
    pub(crate) fn into_net_error(self) -> NetError {
        match self {
            NetworkIdentityError::NotAuthority => NetError::Conflict,
            NetworkIdentityError::OwnerNotConnected => NetError::NotConnected,
            NetworkIdentityError::EntityDead | NetworkIdentityError::CommandsUnavailable => {
                NetError::Transport(self.to_string())
            }
        }
    }
}

/// Set authority-side ownership, including before a new node's first replication emission.
pub fn set_network_owner(
    world: &mut World,
    entity: Entity,
    owner: Option<ConnectionId>,
) -> Result<(), NetworkIdentityError> {
    validate_world_owner_change(world, entity, owner)?;
    let previous = world.get_component::<NetworkOwner>(entity).map(|owner| owner.0);
    if previous != owner
        && let Some(mut progress) = world.get_resource_mut::<super::ScriptInputProgress>()
    {
        progress.clear_entity(entity);
    }
    if let Some(owner) = owner {
        world.register_component::<NetworkOwner>("NetworkOwner");
        world.add_component(entity, NetworkOwner(owner));
    } else {
        world.remove_component::<NetworkOwner>(entity);
    }
    Ok(())
}

/// Close one client connection on the authority; a peer that is not connected is ignored.
pub fn disconnect_network_peer(world: &World, peer: ConnectionId) -> Result<(), NetworkIdentityError> {
    let (_, connected) = validate_world_peer_disconnect(world, peer)?;
    if !connected {
        return Ok(());
    }
    let Some(net) = world.get_resource::<NetSession>() else {
        tracing::debug!(?peer, "skipped peer disconnect without a network session");
        return Ok(());
    };
    if let Err(error) = net.disconnect(peer) {
        tracing::debug!(?peer, %error, "discarded peer disconnect");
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

/// Returns the authority generation and whether `peer` is currently connected.
pub(crate) fn validate_world_peer_disconnect(
    world: &World,
    peer: ConnectionId,
) -> Result<(u64, bool), NetworkIdentityError> {
    validate_peer_disconnect(world.get_resource::<ReplicationBridgeSession>().as_deref(), peer)
}

fn validate_owner_change(
    alive: bool,
    bridge: Option<&ReplicationBridgeSession>,
    owner: Option<ConnectionId>,
) -> Result<u64, NetworkIdentityError> {
    let bridge = authority_bridge(bridge)?;
    if !alive {
        return Err(NetworkIdentityError::EntityDead);
    }
    if owner.is_some_and(|owner| owner.0 == 0 || !bridge.peers().contains(&owner)) {
        return Err(NetworkIdentityError::OwnerNotConnected);
    }
    Ok(bridge.status().generation)
}

fn validate_peer_disconnect(
    bridge: Option<&ReplicationBridgeSession>,
    peer: ConnectionId,
) -> Result<(u64, bool), NetworkIdentityError> {
    let bridge = authority_bridge(bridge)?;
    let connected = peer.0 != 0 && bridge.peers().contains(&peer);
    Ok((bridge.status().generation, connected))
}

fn authority_bridge(
    bridge: Option<&ReplicationBridgeSession>,
) -> Result<&ReplicationBridgeSession, NetworkIdentityError> {
    let bridge = bridge.ok_or(NetworkIdentityError::NotAuthority)?;
    if !matches!(bridge.status().role, SessionRole::Server | SessionRole::Host) {
        return Err(NetworkIdentityError::NotAuthority);
    }
    Ok(bridge)
}
