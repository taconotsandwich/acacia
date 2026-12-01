use std::collections::HashSet;

use acacia_core::Entity;
use acacia_ecs::World;

use crate::core::net::ConnectionId;
use crate::interpolation::registry::InterpolationRegistry;
use crate::replication::entity::NetworkEntityId;
use crate::replication::entity::NetworkEntityMappings;
use crate::replication::systems::validation::{
    check_message_bounds, check_spawn_capacity, require_active_mapping, require_active_removal_mapping,
    validate_structural_identities,
};
use crate::replication::wire::{ReplicatedTypeId, ReplicationMessage};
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
            spawned.push((*network_id, entity, StandaloneSpawnAcquisition::HydratedReservation));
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
    check_message_bounds(message, false)?;
    let mappings = world
        .get_resource::<NetworkEntityMappings>()
        .ok_or_else(|| "NetworkEntityMappings is missing".to_owned())?;
    let structure = validate_structural_identities(world, &mappings, peer, message)?;

    let mut component_keys = HashSet::with_capacity(message.entries.len() + message.removals.len());
    for removal in &message.removals {
        if !component_keys.insert((removal.entity, removal.type_id)) {
            return Err(format!(
                "duplicate component removal ({:?}, 0x{:016x})",
                removal.entity, removal.type_id
            ));
        }
        if structure.spawns.contains(&removal.entity) || structure.despawns.contains(&removal.entity) {
            return Err(format!(
                "component removal for {:?} conflicts with an entity structural change",
                removal.entity
            ));
        }
        let registered = world
            .get_resource::<InterpolationRegistry>()
            .is_some_and(|registry| registry.by_wire(ReplicatedTypeId(removal.type_id)).is_some());
        if !registered {
            return Err(format!(
                "component removal wire id 0x{:016x} is not registered",
                removal.type_id
            ));
        }
        require_active_removal_mapping(world, &mappings, peer, removal.entity)?;
    }
    let mut hydrated = HashSet::with_capacity(message.spawns.len());
    for entry in &message.entries {
        if !component_keys.insert((entry.entity, entry.type_id)) {
            return Err(format!(
                "duplicate or conflicting component identity ({:?}, 0x{:016x})",
                entry.entity, entry.type_id
            ));
        }
        if structure.despawns.contains(&entry.entity) {
            return Err(format!(
                "despawn identity {:?} also carries component state",
                entry.entity
            ));
        }
        if structure.spawns.contains(&entry.entity) {
            if !entry.full {
                return Err(format!(
                    "spawn identity {:?} carries a delta before hydration",
                    entry.entity
                ));
            }
            hydrated.insert(entry.entity);
            continue;
        }
        require_active_mapping(world, &mappings, peer, entry.entity, false)?;
    }
    if let Some(unhydrated) = structure.spawns.difference(&hydrated).next() {
        return Err(format!("spawn identity {unhydrated:?} has no full component hydration"));
    }

    check_spawn_capacity(&mappings, peer, &structure)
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
            StandaloneSpawnAcquisition::AddedDomain | StandaloneSpawnAcquisition::CreatedPhysical => {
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
