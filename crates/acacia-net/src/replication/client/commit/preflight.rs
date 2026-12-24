use super::super::super::entity::{InboundEntityLeaseState, NetworkEntityId, NetworkEntityMappings};
use super::super::ClientApplyError;
use super::super::entity::preflight_entity_teardown;
use super::super::plan::{BatchPlan, DespawnPlan, EntityPlan, EntityTarget, ScriptStorageValue, SpawnLeasePlan};
use crate::core::net::ConnectionId;
use acacia_ecs::World;
use acacia_scripting_core::managed_dispatch::has_managed_dispatch_callback;
use std::collections::BTreeMap;
use {
    acacia_script_fields::ScriptReferenceTable,
    acacia_scripting_core::{ManagedScriptStore, ScriptTypeId},
};

pub(in super::super) fn preflight_commit_batch(
    world: &World,
    peer: ConnectionId,
    plan: &BatchPlan,
) -> Result<(), ClientApplyError> {
    if world.get_resource::<ManagedScriptStore>().is_none() {
        return Err(ClientApplyError::MissingManagedScriptStore);
    }
    if plan.has_retirements && !has_managed_dispatch_callback(world) {
        return Err(ClientApplyError::MissingRetirementDispatcher);
    }
    let mappings = world
        .get_resource::<NetworkEntityMappings>()
        .ok_or(ClientApplyError::MissingMappings)?;
    for owner in &plan.owners {
        super::super::owner::preflight_owner(world, owner)?;
        if let EntityTarget::Existing(entity) = owner.target
            && (mappings.resolve(peer, owner.network_id) != Some(entity)
                || mappings.inbound_state(peer, owner.network_id) != Some(InboundEntityLeaseState::Active))
        {
            return Err(ClientApplyError::CommitInvariant(
                "ownership mapping changed after preparation",
            ));
        }
    }
    for despawn in &plan.despawns {
        if mappings.resolve(peer, despawn.network_id) != Some(despawn.entity)
            || mappings.inbound_state(peer, despawn.network_id) != Some(despawn.lease_state)
            || !world.is_alive(despawn.entity)
        {
            return Err(ClientApplyError::CommitInvariant(
                "despawn target changed after preparation",
            ));
        }
    }
    preflight_entity_teardown(world, plan.despawns.iter().flat_map(DespawnPlan::entities))?;

    super::super::nodes::preflight(world, peer, &plan.spawns)?;
    let mut spawn_targets = BTreeMap::new();
    let mut new_spawn_count = 0usize;
    for spawn in &plan.spawns {
        if let Some(dimension) = spawn.node.map(|node| node.dimension) {
            acacia_node::validate_node_initialization(world, spawn.lease.entity(), dimension)?;
        }
        if spawn_targets.insert(spawn.network_id, spawn.lease).is_some() {
            return Err(ClientApplyError::CommitInvariant(
                "spawn plan contains a duplicate network entity",
            ));
        }
        match spawn.lease {
            SpawnLeasePlan::Asset(entity) => {
                if mappings.resolve(peer, spawn.network_id).is_some() || !world.is_alive(entity) {
                    return Err(ClientApplyError::CommitInvariant("staged asset identity changed"));
                }
                new_spawn_count += 1;
            }
            SpawnLeasePlan::Reserved(entity)
                if mappings.resolve(peer, spawn.network_id) == Some(entity)
                    && mappings.inbound_state(peer, spawn.network_id) == Some(InboundEntityLeaseState::Reserved)
                    && world.is_alive(entity) => {}
            SpawnLeasePlan::Reserved(_) => {
                return Err(ClientApplyError::CommitInvariant(
                    "reserved spawn changed after preparation",
                ));
            }
            SpawnLeasePlan::New if mappings.resolve(peer, spawn.network_id).is_none() => {
                new_spawn_count += 1;
            }
            SpawnLeasePlan::New => {
                return Err(ClientApplyError::CommitInvariant(
                    "new spawn became mapped after preparation",
                ));
            }
        }
    }
    mappings
        .check_capacity(peer, new_spawn_count.saturating_sub(plan.despawns.len()))
        .map_err(|_| ClientApplyError::CommitInvariant("network entity capacity changed after preparation"))?;

    for entity_plan in plan
        .entities
        .iter()
        .chain(plan.despawns.iter().filter_map(|despawn| despawn.cleanup.as_ref()))
    {
        preflight_entity_plan(world, peer, &mappings, &spawn_targets, entity_plan)?;
    }
    Ok(())
}

fn preflight_entity_plan(
    world: &World,
    peer: ConnectionId,
    mappings: &NetworkEntityMappings,
    spawn_targets: &BTreeMap<NetworkEntityId, SpawnLeasePlan>,
    entity_plan: &EntityPlan,
) -> Result<(), ClientApplyError> {
    let (target_entity, target_is_new) = match entity_plan.target {
        EntityTarget::Existing(entity) => {
            if mappings.resolve(peer, entity_plan.network_id) != Some(entity)
                || mappings.inbound_state(peer, entity_plan.network_id) != Some(InboundEntityLeaseState::Active)
                || !world.is_alive(entity)
            {
                return Err(ClientApplyError::CommitInvariant(
                    "entity plan target changed after preparation",
                ));
            }
            (Some(entity), false)
        }
        EntityTarget::Spawn {
            network_id, existing, ..
        } => {
            if network_id != entity_plan.network_id {
                return Err(ClientApplyError::CommitInvariant(
                    "entity plan spawn identity changed after preparation",
                ));
            }
            let lease = spawn_targets.get(&network_id).ok_or(ClientApplyError::CommitInvariant(
                "entity plan references an absent spawn",
            ))?;
            let entity = lease.entity();
            if entity != existing {
                return Err(ClientApplyError::CommitInvariant(
                    "entity plan reused spawn target changed after preparation",
                ));
            }
            (entity, existing.is_none())
        }
    };
    let store = world
        .get_resource::<ManagedScriptStore>()
        .ok_or(ClientApplyError::MissingManagedScriptStore)?;
    for storage in &entity_plan.storage_writes {
        let fixed_fields = match &storage.value {
            #[cfg(feature = "native-script-replication")]
            ScriptStorageValue::Native { component, .. } => {
                let present =
                    target_entity.is_some_and(|entity| world.component_added_at(entity, *component).is_some());
                if present == storage.insert {
                    return Err(ClientApplyError::CommitInvariant(
                        "native script storage changed after preparation",
                    ));
                }
                continue;
            }
            ScriptStorageValue::Managed { fixed_fields, .. } => fixed_fields,
        };
        let existing = target_entity
            .and_then(|entity| store.get(entity, ScriptTypeId::from_raw_unchecked(storage.script_type_id)));
        if storage.insert {
            if existing.is_some() {
                return Err(ClientApplyError::CommitInvariant(
                    "new script storage appeared after preparation",
                ));
            }
        } else if existing.is_none_or(|entry| entry.fixed_fields().len() != fixed_fields.len()) {
            return Err(ClientApplyError::CommitInvariant(
                "existing script storage changed after preparation",
            ));
        }
    }
    for removal in &entity_plan.removals {
        let Some(entity) = target_entity else {
            return Err(ClientApplyError::CommitInvariant(
                "new entity cannot remove script storage",
            ));
        };
        let present = removal.native_component.map_or_else(
            || store.contains(entity, ScriptTypeId::from_raw_unchecked(removal.script_type_id)),
            |component| world.component_added_at(entity, component).is_some(),
        );
        if !present {
            return Err(ClientApplyError::CommitInvariant(
                "removed script storage disappeared after preparation",
            ));
        }
    }
    let Some(references) = entity_plan.references.as_ref() else {
        return Ok(());
    };
    references.staged.validate_graph()?;
    match references.base {
        Some((owner, revision, graph_revision)) => {
            if target_is_new {
                return Err(ClientApplyError::CommitInvariant(
                    "new spawn unexpectedly has a reference-table base",
                ));
            }
            let entity = target_entity.ok_or(ClientApplyError::CommitInvariant(
                "new spawn unexpectedly has a reference-table base",
            ))?;
            let live = world
                .get_component::<ScriptReferenceTable>(entity)
                .ok_or(ClientApplyError::CommitInvariant(
                    "reference table disappeared after preparation",
                ))?;
            if live.owner() != owner
                || live.revision() != revision
                || live.graph_revision() != graph_revision
                || live.entity() != references.staged.entity()
            {
                return Err(ClientApplyError::CommitInvariant(
                    "reference table changed after preparation",
                ));
            }
        }
        None => {
            if references.remove_component {
                return Err(ClientApplyError::CommitInvariant(
                    "new reference table cannot be removed",
                ));
            }
            if target_is_new {
                if references.staged.entity().is_some()
                    || target_entity.is_some_and(|entity| world.get_component::<ScriptReferenceTable>(entity).is_some())
                {
                    return Err(ClientApplyError::CommitInvariant(
                        "new reference table target changed after preparation",
                    ));
                }
            } else {
                let entity = target_entity.ok_or(ClientApplyError::CommitInvariant(
                    "existing reference table target disappeared",
                ))?;
                if world.get_component::<ScriptReferenceTable>(entity).is_some()
                    || references.staged.entity() != Some(entity)
                {
                    return Err(ClientApplyError::CommitInvariant(
                        "new reference table target changed after preparation",
                    ));
                }
            }
        }
    }
    Ok(())
}
