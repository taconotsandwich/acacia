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
    fn network_identity(&self, entity: Entity) -> Option<NetworkIdentity>;
    fn network_peer_ready(&self, peer: ConnectionId) -> bool;
}

#[cfg(feature = "native-script-replication")]
impl NetworkScriptExt for acacia_script_rs::ScriptCtx<'_> {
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
    #[error("entity has no authoritative replication identity")]
    NotReplicated,
    #[error("owner is not a connected client")]
    OwnerNotConnected,
}

pub fn set_network_owner(
    world: &mut World,
    entity: Entity,
    owner: Option<ConnectionId>,
) -> Result<(), NetworkIdentityError> {
    let bridge = world
        .get_resource::<ReplicationBridgeSession>()
        .ok_or(NetworkIdentityError::NotAuthority)?;
    if !matches!(
        bridge.status().role,
        ReplicationBridgeRole::Server | ReplicationBridgeRole::Host
    ) {
        return Err(NetworkIdentityError::NotAuthority);
    }
    if !world.is_alive(entity) {
        return Err(NetworkIdentityError::EntityDead);
    }
    if world
        .get_resource::<NetworkEntityRegistry>()
        .and_then(|registry| registry.id_for(entity))
        .is_none()
    {
        return Err(NetworkIdentityError::NotReplicated);
    }
    if owner.is_some_and(|owner| owner.0 == 0 || !bridge.peers().contains(&owner)) {
        return Err(NetworkIdentityError::OwnerNotConnected);
    }
    drop(bridge);
    if let Some(owner) = owner {
        world.register_component::<NetworkOwner>("NetworkOwner");
        world.add_component(entity, NetworkOwner(owner));
    } else {
        world.remove_component::<NetworkOwner>(entity);
    }
    Ok(())
}
