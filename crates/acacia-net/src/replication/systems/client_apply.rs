use std::collections::{HashMap, HashSet};

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::World;

use super::validation::{
    check_message_bounds, check_spawn_capacity, require_active_mapping, require_active_removal_mapping,
    validate_structural_identities,
};
use crate::core::net::ConnectionId;
use crate::replication::entity::{
    InboundEntityDomain, InboundEntityLeaseState, NetworkEntityId, NetworkEntityMappings,
};
use crate::replication::registry::ReplicationRegistry;
use crate::replication::wire::{ReplicatedTypeId, ReplicationMessage};

#[derive(Clone)]
struct ApplyRecord {
    rust_type_id: ComponentTypeId,
    prepare_full: crate::replication::registry::PrepareFullFn,
    prepare_delta: crate::replication::registry::PrepareDeltaFn,
}

struct PreparedComponent {
    network_id: NetworkEntityId,
    apply: crate::replication::registry::PreparedComponentApply,
}

struct PreparedRemoval {
    entity: Entity,
    rust_type_id: ComponentTypeId,
    wire_id: ReplicatedTypeId,
}

pub(super) struct PreparedMessage {
    removals: Vec<PreparedRemoval>,
    components: Vec<PreparedComponent>,
}

pub(super) fn prepare_message(
    world: &World,
    peer: ConnectionId,
    message: &ReplicationMessage,
) -> Result<PreparedMessage, String> {
    let apply_table = build_apply_table(world);
    validate_structure(world, peer, message)?;
    let mappings = world
        .get_resource::<NetworkEntityMappings>()
        .ok_or_else(|| "NetworkEntityMappings is missing".to_owned())?;
    let spawn_ids: HashSet<_> = message.spawns.iter().copied().collect();
    let despawn_ids: HashSet<_> = message.despawns.iter().copied().collect();
    let mut component_keys = HashSet::with_capacity(message.entries.len() + message.removals.len());
    let mut removals = Vec::with_capacity(message.removals.len());
    for removal in &message.removals {
        if !component_keys.insert((removal.entity, removal.type_id)) {
            return Err(format!(
                "duplicate component removal ({:?}, 0x{:016x})",
                removal.entity, removal.type_id
            ));
        }
        if spawn_ids.contains(&removal.entity) || despawn_ids.contains(&removal.entity) {
            return Err(format!(
                "component removal for {:?} conflicts with an entity structural change",
                removal.entity
            ));
        }
        let wire_id = ReplicatedTypeId(removal.type_id);
        let record = apply_table
            .get(&wire_id)
            .ok_or_else(|| format!("component removal wire id 0x{:016x} is not registered", removal.type_id))?;
        let entity = require_active_removal_mapping(world, &mappings, peer, removal.entity)?;
        if !world.has_component_by_id(entity, record.rust_type_id) {
            return Err(format!(
                "component removal identity {:?} does not hold type 0x{:016x}",
                removal.entity, removal.type_id
            ));
        }
        removals.push(PreparedRemoval {
            entity,
            rust_type_id: record.rust_type_id,
            wire_id,
        });
    }
    let mut hydrated = HashSet::with_capacity(message.spawns.len());
    let mut components = Vec::with_capacity(message.entries.len());

    for entry in &message.entries {
        if !component_keys.insert((entry.entity, entry.type_id)) {
            return Err(format!(
                "duplicate or conflicting component identity ({:?}, 0x{:016x})",
                entry.entity, entry.type_id
            ));
        }
        if despawn_ids.contains(&entry.entity) {
            return Err(format!(
                "despawn identity {:?} also carries component state",
                entry.entity
            ));
        }
        let wire_id = ReplicatedTypeId(entry.type_id);
        let record = apply_table
            .get(&wire_id)
            .ok_or_else(|| format!("component wire id 0x{:016x} is not registered", entry.type_id))?;
        if spawn_ids.contains(&entry.entity) {
            if !entry.full {
                return Err(format!(
                    "spawn identity {:?} carries a delta before hydration",
                    entry.entity
                ));
            }
            components.push(PreparedComponent {
                network_id: entry.entity,
                apply: (record.prepare_full)(&entry.payload)?,
            });
            hydrated.insert(entry.entity);
            continue;
        }

        let entity = require_active_mapping(world, &mappings, peer, entry.entity, true)?;
        let apply = if entry.full {
            (record.prepare_full)(&entry.payload)?
        } else {
            (record.prepare_delta)(world, entity, &entry.payload)?
        };
        components.push(PreparedComponent {
            network_id: entry.entity,
            apply,
        });
    }
    if let Some(unhydrated) = spawn_ids.difference(&hydrated).next() {
        return Err(format!("spawn identity {unhydrated:?} has no full component hydration"));
    }
    Ok(PreparedMessage { removals, components })
}

fn build_apply_table(world: &World) -> HashMap<ReplicatedTypeId, ApplyRecord> {
    world
        .resource::<ReplicationRegistry>()
        .iter()
        .map(|record| {
            (
                record.wire_id,
                ApplyRecord {
                    rust_type_id: record.rust_type_id,
                    prepare_full: record.prepare_full.clone(),
                    prepare_delta: record.prepare_delta.clone(),
                },
            )
        })
        .collect()
}

fn validate_structure(world: &World, peer: ConnectionId, message: &ReplicationMessage) -> Result<(), String> {
    check_message_bounds(message, true)?;
    let mappings = world
        .get_resource::<NetworkEntityMappings>()
        .ok_or_else(|| "NetworkEntityMappings is missing".to_owned())?;
    let structure = validate_structural_identities(world, &mappings, peer, message)?;
    check_spawn_capacity(&mappings, peer, &structure)
}

pub(super) fn apply_message(
    world: &mut World,
    peer: ConnectionId,
    message: &ReplicationMessage,
    prepared: PreparedMessage,
) -> Result<(), String> {
    for network_id in &message.despawns {
        let entity = world
            .resource::<NetworkEntityMappings>()
            .resolve_inbound(peer, *network_id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("identity {network_id:?} lost its mapping"))?;
        remove_component_domain_state(world, entity)?;
        let release = world
            .resource_mut::<NetworkEntityMappings>()
            .release_inbound(peer, *network_id, InboundEntityDomain::Components)
            .map_err(|error| error.to_string())?;
        if release.physical_removed && !world.despawn(entity) {
            return Err(format!(
                "identity {network_id:?} died before its final lease was released"
            ));
        }
    }

    let PreparedMessage { removals, components } = prepared;
    for removal in removals {
        world
            .remove_component_by_id(removal.entity, removal.rust_type_id)
            .map_err(|error| error.to_string())?;
        forget_interpolated_component(world, removal.entity, removal.wire_id);
    }

    let mut spawned = Vec::with_capacity(message.spawns.len());
    for network_id in &message.spawns {
        let acquisition = acquire_spawn(world, peer, *network_id);
        let (entity, acquisition) = match acquisition {
            Ok(acquisition) => acquisition,
            Err(error) => {
                rollback_spawned_entities(world, peer, &spawned);
                return Err(error);
            }
        };
        spawned.push(SpawnedLocalEntity {
            network_id: *network_id,
            entity,
            acquisition,
        });
    }

    for component in components {
        let entity = world
            .resource::<NetworkEntityMappings>()
            .resolve_inbound(peer, component.network_id)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("identity {:?} lost its mapping", component.network_id))?;
        (component.apply)(world, entity);
    }
    Ok(())
}

fn acquire_spawn(
    world: &mut World,
    peer: ConnectionId,
    network_id: NetworkEntityId,
) -> Result<(Entity, SpawnAcquisition), String> {
    let state = {
        let mappings = world.resource::<NetworkEntityMappings>();
        mappings
            .inbound_state(peer, network_id, InboundEntityDomain::Components)
            .map_err(|error| error.to_string())?
    };
    if state == Some(InboundEntityLeaseState::Reserved) {
        let entity = world
            .resource_mut::<NetworkEntityMappings>()
            .hydrate_reserved(peer, network_id, InboundEntityDomain::Components)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("identity {network_id:?} lost its reservation"))?;
        return Ok((entity, SpawnAcquisition::HydratedReservation));
    }

    let existing = {
        let mappings = world.resource::<NetworkEntityMappings>();
        mappings
            .resolve_inbound(peer, network_id)
            .map_err(|error| error.to_string())?
    };
    let (entity, acquisition) = existing.map_or_else(
        || (world.spawn(), SpawnAcquisition::CreatedPhysical),
        |entity| (entity, SpawnAcquisition::AddedDomain),
    );
    if let Err(error) =
        world
            .resource_mut::<NetworkEntityMappings>()
            .insert(peer, network_id, entity, InboundEntityDomain::Components)
    {
        if acquisition == SpawnAcquisition::CreatedPhysical {
            world.despawn(entity);
        }
        return Err(error.to_string());
    }
    Ok((entity, acquisition))
}

fn rollback_spawned_entities(world: &mut World, peer: ConnectionId, spawned: &[SpawnedLocalEntity]) {
    for spawned in spawned {
        match spawned.acquisition {
            SpawnAcquisition::HydratedReservation => {
                let restored = world.resource_mut::<NetworkEntityMappings>().restore_reservation(
                    peer,
                    spawned.network_id,
                    InboundEntityDomain::Components,
                );
                debug_assert_eq!(restored, Ok(true));
            }
            SpawnAcquisition::AddedDomain | SpawnAcquisition::CreatedPhysical => {
                let release = world
                    .resource_mut::<NetworkEntityMappings>()
                    .release_inbound(peer, spawned.network_id, InboundEntityDomain::Components)
                    .expect("spawned component-domain lease exists during rollback");
                if release.physical_removed {
                    world.despawn(spawned.entity);
                }
            }
        }
    }
}

struct SpawnedLocalEntity {
    network_id: NetworkEntityId,
    entity: Entity,
    acquisition: SpawnAcquisition,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SpawnAcquisition {
    HydratedReservation,
    AddedDomain,
    CreatedPhysical,
}

pub(super) fn remove_component_domain_state(world: &mut World, entity: Entity) -> Result<(), String> {
    let component_ids = world
        .get_resource::<ReplicationRegistry>()
        .map(|registry| registry.iter().map(|record| record.rust_type_id).collect::<Vec<_>>())
        .unwrap_or_default();
    forget_interpolated_entity(world, entity);
    for component_id in component_ids {
        world
            .remove_component_by_id(entity, component_id)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[cfg(feature = "interpolation")]
fn forget_interpolated_entity(world: &mut World, entity: Entity) {
    let forgetters: Vec<crate::interpolation::registry::ForgetEntityFn> = world
        .get_resource::<crate::interpolation::registry::InterpolationRegistry>()
        .map(|registry| registry.iter().map(|record| record.forget_entity.clone()).collect())
        .unwrap_or_default();
    for forget in forgetters {
        forget(world, entity);
    }
}

#[cfg(feature = "interpolation")]
fn forget_interpolated_component(world: &mut World, entity: Entity, wire_id: ReplicatedTypeId) {
    let forget = world
        .get_resource::<crate::interpolation::registry::InterpolationRegistry>()
        .and_then(|registry| registry.by_wire(wire_id).map(|record| record.forget_snapshot.clone()));
    if let Some(forget) = forget {
        forget(world, entity);
    }
}

#[cfg(not(feature = "interpolation"))]
fn forget_interpolated_entity(_world: &mut World, _entity: Entity) {}

#[cfg(not(feature = "interpolation"))]
fn forget_interpolated_component(_world: &mut World, _entity: Entity, _wire_id: ReplicatedTypeId) {}
