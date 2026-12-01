use std::collections::HashSet;

use acacia_core::Entity;
use acacia_ecs::World;

use crate::core::net::ConnectionId;
use crate::replication::entity::{
    InboundEntityDomain, InboundEntityLeaseState, NetworkEntityId, NetworkEntityMappings,
};
use crate::replication::wire::{
    MAX_COMPONENT_REMOVALS_PER_MESSAGE, MAX_REPLICATION_ENTRIES_PER_MESSAGE, MAX_STRUCTURAL_ENTITIES_PER_MESSAGE,
    ReplicationMessage,
};

pub(crate) struct ValidatedStructure {
    pub(crate) spawns: HashSet<NetworkEntityId>,
    pub(crate) despawns: HashSet<NetworkEntityId>,
    pub(crate) new_spawn_count: usize,
    pub(crate) removed_physical_count: usize,
}

pub(crate) fn check_message_bounds(message: &ReplicationMessage, detailed: bool) -> Result<(), String> {
    if message.entries.len() > MAX_REPLICATION_ENTRIES_PER_MESSAGE {
        return Err(if detailed {
            format!(
                "component entry count {} exceeds {}",
                message.entries.len(),
                MAX_REPLICATION_ENTRIES_PER_MESSAGE
            )
        } else {
            "component entry count exceeds the bounded limit".to_owned()
        });
    }
    if message.spawns.len() > MAX_STRUCTURAL_ENTITIES_PER_MESSAGE
        || message.despawns.len() > MAX_STRUCTURAL_ENTITIES_PER_MESSAGE
    {
        return Err("structural entry count exceeds the bounded limit".to_owned());
    }
    if message.removals.len() > MAX_COMPONENT_REMOVALS_PER_MESSAGE {
        return Err(if detailed {
            format!(
                "component removal count {} exceeds {}",
                message.removals.len(),
                MAX_COMPONENT_REMOVALS_PER_MESSAGE
            )
        } else {
            "component removal count exceeds the bounded limit".to_owned()
        });
    }
    Ok(())
}

pub(crate) fn validate_structural_identities(
    world: &World,
    mappings: &NetworkEntityMappings,
    peer: ConnectionId,
    message: &ReplicationMessage,
) -> Result<ValidatedStructure, String> {
    let mut spawns = HashSet::with_capacity(message.spawns.len());
    let mut new_spawn_count = 0usize;
    for network_id in &message.spawns {
        if !spawns.insert(*network_id) {
            return Err(format!("duplicate spawn identity {network_id:?}"));
        }
        match mappings
            .inbound_state(peer, *network_id, InboundEntityDomain::Components)
            .map_err(|error| error.to_string())?
        {
            Some(InboundEntityLeaseState::Active) => {
                return Err(format!(
                    "spawn identity {network_id:?} already owns the component domain"
                ));
            }
            Some(InboundEntityLeaseState::Reserved) | None => {}
        }
        if let Some(entity) = mappings
            .resolve_inbound(peer, *network_id)
            .map_err(|error| error.to_string())?
        {
            if !world.is_alive(entity) {
                return Err(format!(
                    "spawn identity {network_id:?} resolves to dead local entity {entity:?}"
                ));
            }
        } else {
            new_spawn_count += 1;
        }
    }

    let mut despawns = HashSet::with_capacity(message.despawns.len());
    let mut removed_physical_count = 0usize;
    for network_id in &message.despawns {
        if !despawns.insert(*network_id) {
            return Err(format!("duplicate despawn identity {network_id:?}"));
        }
        if spawns.contains(network_id) {
            return Err(format!("identity {network_id:?} is both spawned and despawned"));
        }
        match mappings
            .inbound_state(peer, *network_id, InboundEntityDomain::Components)
            .map_err(|error| error.to_string())?
        {
            Some(InboundEntityLeaseState::Active) => {}
            Some(InboundEntityLeaseState::Reserved) => {
                return Err(format!(
                    "reserved identity {network_id:?} cannot despawn before hydration"
                ));
            }
            None => {
                return Err(format!("despawn identity {network_id:?} has no component-domain lease"));
            }
        }
        let entity = mappings
            .resolve_inbound(peer, *network_id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("despawn identity {network_id:?} is not mapped"))?;
        if !world.is_alive(entity) {
            return Err(format!(
                "despawn identity {network_id:?} resolves to dead local entity {entity:?}"
            ));
        }
        removed_physical_count += usize::from(
            mappings
                .inbound_release_removes_physical(peer, *network_id, InboundEntityDomain::Components)
                .map_err(|error| error.to_string())?,
        );
    }

    Ok(ValidatedStructure {
        spawns,
        despawns,
        new_spawn_count,
        removed_physical_count,
    })
}

pub(crate) fn check_spawn_capacity(
    mappings: &NetworkEntityMappings,
    peer: ConnectionId,
    structure: &ValidatedStructure,
) -> Result<(), String> {
    mappings
        .check_capacity(
            peer,
            structure
                .new_spawn_count
                .saturating_sub(structure.removed_physical_count),
        )
        .map_err(|error| error.to_string())
}

pub(crate) fn require_active_mapping(
    world: &World,
    mappings: &NetworkEntityMappings,
    peer: ConnectionId,
    network_id: NetworkEntityId,
    check_unmapped_before_lease: bool,
) -> Result<Entity, String> {
    match mappings
        .inbound_state(peer, network_id, InboundEntityDomain::Components)
        .map_err(|error| error.to_string())?
    {
        Some(InboundEntityLeaseState::Active) => {}
        Some(InboundEntityLeaseState::Reserved) => {
            return Err(format!(
                "reserved identity {network_id:?} carries state without a spawn"
            ));
        }
        None => {
            if check_unmapped_before_lease
                && mappings
                    .resolve_inbound(peer, network_id)
                    .map_err(|error| error.to_string())?
                    .is_none()
            {
                return Err(format!("component identity {network_id:?} is not mapped"));
            }
            return Err(format!(
                "component identity {network_id:?} has no component-domain lease"
            ));
        }
    }
    let entity = mappings
        .resolve_inbound(peer, network_id)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("component identity {network_id:?} is not mapped"))?;
    if !world.is_alive(entity) {
        return Err(format!(
            "component identity {network_id:?} resolves to dead local entity {entity:?}"
        ));
    }
    Ok(entity)
}

pub(crate) fn require_active_removal_mapping(
    world: &World,
    mappings: &NetworkEntityMappings,
    peer: ConnectionId,
    network_id: NetworkEntityId,
) -> Result<Entity, String> {
    match mappings
        .inbound_state(peer, network_id, InboundEntityDomain::Components)
        .map_err(|error| error.to_string())?
    {
        Some(InboundEntityLeaseState::Active) => {}
        Some(InboundEntityLeaseState::Reserved) => {
            return Err(format!("reserved identity {network_id:?} carries a component removal"));
        }
        None => {
            return Err(format!(
                "component removal identity {network_id:?} has no component-domain lease"
            ));
        }
    }
    let entity = mappings
        .resolve_inbound(peer, network_id)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| format!("component removal identity {network_id:?} is not mapped"))?;
    if !world.is_alive(entity) {
        return Err(format!(
            "component removal identity {network_id:?} resolves to dead local entity {entity:?}"
        ));
    }
    Ok(entity)
}
