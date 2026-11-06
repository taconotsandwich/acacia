use std::collections::HashSet;

use acacia_core::Entity;
use acacia_ecs::World;

use crate::core::net::ConnectionId;
use crate::interpolation::registry::InterpolationRegistry;
use crate::replication::entity::NetworkEntityId;
use crate::replication::wire::{
    MAX_COMPONENT_REMOVALS_PER_MESSAGE, MAX_REPLICATION_ENTRIES_PER_MESSAGE,
    MAX_STRUCTURAL_ENTITIES_PER_MESSAGE, ReplicatedTypeId, ReplicationMessage,
};
use crate::replication::{InboundEntityDomain, InboundEntityLeaseState};

pub(super) fn apply_standalone_structures(
    world: &mut World,
    peer: ConnectionId,
    message: &ReplicationMessage,
) -> Result<(), String> {
    validate_standalone_structures(world, peer, message)?;

    for network_id in &message.despawns {
        let entity = world
            .resource::<crate::replication::entity::NetworkEntityMappings>()
            .resolve_inbound(peer, *network_id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("unmapped despawn identity {network_id:?}"))?;
        forget_interpolated_entity(world, entity);
        let release = world
            .resource_mut::<crate::replication::entity::NetworkEntityMappings>()
            .release_inbound(peer, *network_id, InboundEntityDomain::Components)
            .map_err(|error| error.to_string())?;
        if release.physical_removed {
            world.despawn(entity);
        }
    }
    for removal in &message.removals {
        let entity = world
            .resource::<crate::replication::entity::NetworkEntityMappings>()
            .resolve_inbound(peer, removal.entity)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("unmapped component removal identity {:?}", removal.entity))?;
        forget_interpolated_component(world, entity, ReplicatedTypeId(removal.type_id));
    }
    let mut spawned = Vec::with_capacity(message.spawns.len());
    for network_id in &message.spawns {
        let state = world
            .resource::<crate::replication::entity::NetworkEntityMappings>()
            .inbound_state(peer, *network_id, InboundEntityDomain::Components)
            .map_err(|error| error.to_string())?;
        if state == Some(InboundEntityLeaseState::Reserved) {
            let entity = world
                .resource_mut::<crate::replication::entity::NetworkEntityMappings>()
                .hydrate_reserved(peer, *network_id, InboundEntityDomain::Components)
                .map_err(|error| error.to_string())?
                .ok_or_else(|| format!("spawn reservation {network_id:?} disappeared"))?;
            spawned.push((
                *network_id,
                entity,
                StandaloneSpawnAcquisition::HydratedReservation,
            ));
            continue;
        }
        let existing = world
            .resource::<crate::replication::entity::NetworkEntityMappings>()
            .resolve_inbound(peer, *network_id)
            .map_err(|error| error.to_string())?;
        let (entity, acquisition) = if let Some(entity) = existing {
            (entity, StandaloneSpawnAcquisition::AddedDomain)
        } else {
            (world.spawn(), StandaloneSpawnAcquisition::CreatedPhysical)
        };
        if let Err(error) = world
            .resource_mut::<crate::replication::entity::NetworkEntityMappings>()
            .insert(peer, *network_id, entity, InboundEntityDomain::Components)
        {
            if acquisition == StandaloneSpawnAcquisition::CreatedPhysical {
                world.despawn(entity);
            }
            rollback_standalone_spawns(world, peer, &spawned);
            return Err(error.to_string());
        }
        spawned.push((*network_id, entity, acquisition));
    }
    Ok(())
}

fn validate_standalone_structures(
    world: &World,
    peer: ConnectionId,
    message: &ReplicationMessage,
) -> Result<(), String> {
    if message.entries.len() > MAX_REPLICATION_ENTRIES_PER_MESSAGE {
        return Err("component entry count exceeds the bounded limit".to_owned());
    }
    if message.spawns.len() > MAX_STRUCTURAL_ENTITIES_PER_MESSAGE
        || message.despawns.len() > MAX_STRUCTURAL_ENTITIES_PER_MESSAGE
    {
        return Err("structural entry count exceeds the bounded limit".to_owned());
    }
    if message.removals.len() > MAX_COMPONENT_REMOVALS_PER_MESSAGE {
        return Err("component removal count exceeds the bounded limit".to_owned());
    }

    let mappings = world
        .get_resource::<crate::replication::entity::NetworkEntityMappings>()
        .ok_or_else(|| "NetworkEntityMappings is missing".to_owned())?;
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
            return Err(format!(
                "identity {network_id:?} is both spawned and despawned"
            ));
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
                return Err(format!(
                    "despawn identity {network_id:?} has no component-domain lease"
                ));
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
                .inbound_release_removes_physical(
                    peer,
                    *network_id,
                    InboundEntityDomain::Components,
                )
                .map_err(|error| error.to_string())?,
        );
    }

    let mut component_keys = HashSet::with_capacity(message.entries.len() + message.removals.len());
    for removal in &message.removals {
        if !component_keys.insert((removal.entity, removal.type_id)) {
            return Err(format!(
                "duplicate component removal ({:?}, 0x{:016x})",
                removal.entity, removal.type_id
            ));
        }
        if spawns.contains(&removal.entity) || despawns.contains(&removal.entity) {
            return Err(format!(
                "component removal for {:?} conflicts with an entity structural change",
                removal.entity
            ));
        }
        let registered = world
            .get_resource::<InterpolationRegistry>()
            .is_some_and(|registry| {
                registry
                    .by_wire(ReplicatedTypeId(removal.type_id))
                    .is_some()
            });
        if !registered {
            return Err(format!(
                "component removal wire id 0x{:016x} is not registered",
                removal.type_id
            ));
        }
        match mappings
            .inbound_state(peer, removal.entity, InboundEntityDomain::Components)
            .map_err(|error| error.to_string())?
        {
            Some(InboundEntityLeaseState::Active) => {}
            Some(InboundEntityLeaseState::Reserved) => {
                return Err(format!(
                    "reserved identity {:?} carries a component removal",
                    removal.entity
                ));
            }
            None => {
                return Err(format!(
                    "component removal identity {:?} has no component-domain lease",
                    removal.entity
                ));
            }
        }
        let entity = mappings
            .resolve_inbound(peer, removal.entity)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| {
                format!(
                    "component removal identity {:?} is not mapped",
                    removal.entity
                )
            })?;
        if !world.is_alive(entity) {
            return Err(format!(
                "component removal identity {:?} resolves to dead local entity {entity:?}",
                removal.entity
            ));
        }
    }
    let mut hydrated = HashSet::with_capacity(message.spawns.len());
    for entry in &message.entries {
        if !component_keys.insert((entry.entity, entry.type_id)) {
            return Err(format!(
                "duplicate or conflicting component identity ({:?}, 0x{:016x})",
                entry.entity, entry.type_id
            ));
        }
        if despawns.contains(&entry.entity) {
            return Err(format!(
                "despawn identity {:?} also carries component state",
                entry.entity
            ));
        }
        if spawns.contains(&entry.entity) {
            if !entry.full {
                return Err(format!(
                    "spawn identity {:?} carries a delta before hydration",
                    entry.entity
                ));
            }
            hydrated.insert(entry.entity);
            continue;
        }
        match mappings
            .inbound_state(peer, entry.entity, InboundEntityDomain::Components)
            .map_err(|error| error.to_string())?
        {
            Some(InboundEntityLeaseState::Active) => {}
            Some(InboundEntityLeaseState::Reserved) => {
                return Err(format!(
                    "reserved identity {:?} carries state without a spawn",
                    entry.entity
                ));
            }
            None => {
                return Err(format!(
                    "component identity {:?} has no component-domain lease",
                    entry.entity
                ));
            }
        }
        let entity = mappings
            .resolve_inbound(peer, entry.entity)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("component identity {:?} is not mapped", entry.entity))?;
        if !world.is_alive(entity) {
            return Err(format!(
                "component identity {:?} resolves to dead local entity {entity:?}",
                entry.entity
            ));
        }
    }
    if let Some(unhydrated) = spawns.difference(&hydrated).next() {
        return Err(format!(
            "spawn identity {unhydrated:?} has no full component hydration"
        ));
    }

    mappings
        .check_capacity(peer, new_spawn_count.saturating_sub(removed_physical_count))
        .map_err(|error| error.to_string())
}

fn rollback_standalone_spawns(
    world: &mut World,
    peer: ConnectionId,
    spawned: &[(NetworkEntityId, Entity, StandaloneSpawnAcquisition)],
) {
    for (network_id, entity, acquisition) in spawned {
        match acquisition {
            StandaloneSpawnAcquisition::HydratedReservation => {
                let restored = world
                    .resource_mut::<crate::replication::entity::NetworkEntityMappings>()
                    .restore_reservation(peer, *network_id, InboundEntityDomain::Components);
                debug_assert_eq!(restored, Ok(true));
            }
            StandaloneSpawnAcquisition::AddedDomain
            | StandaloneSpawnAcquisition::CreatedPhysical => {
                let release = world
                    .resource_mut::<crate::replication::entity::NetworkEntityMappings>()
                    .release_inbound(peer, *network_id, InboundEntityDomain::Components)
                    .expect("standalone component-domain spawn exists during rollback");
                if release.physical_removed {
                    world.despawn(*entity);
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum StandaloneSpawnAcquisition {
    HydratedReservation,
    AddedDomain,
    CreatedPhysical,
}

pub(super) fn forget_interpolated_entity(world: &mut World, entity: Entity) {
    let forgetters: Vec<crate::interpolation::registry::ForgetEntityFn> = world
        .resource::<InterpolationRegistry>()
        .iter()
        .map(|record| record.forget_entity.clone())
        .collect();
    for forget in forgetters {
        forget(world, entity);
    }
}

fn forget_interpolated_component(world: &mut World, entity: Entity, wire_id: ReplicatedTypeId) {
    let forget = world
        .resource::<InterpolationRegistry>()
        .by_wire(wire_id)
        .map(|record| record.forget_entity.clone());
    if let Some(forget) = forget {
        forget(world, entity);
    }
}
