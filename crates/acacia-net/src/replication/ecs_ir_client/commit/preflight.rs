use super::super::super::entity::{
    InboundEntityDomain, InboundEntityLeaseState, NetworkEntityId, NetworkEntityMappings,
};
use super::super::EcsIrClientApplyError;
use super::super::entity::preflight_entity_teardown;
use super::super::plan::{BatchPlan, EntityPlan, EntityTarget, ScriptStorageValue, SpawnLeasePlan};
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
) -> Result<(), EcsIrClientApplyError> {
    if world.get_resource::<ManagedScriptStore>().is_none() {
        return Err(EcsIrClientApplyError::MissingManagedScriptStore);
    }
    if plan.has_retirements && !has_managed_dispatch_callback(world) {
        return Err(EcsIrClientApplyError::MissingRetirementDispatcher);
    }
    let mappings = world
        .get_resource::<NetworkEntityMappings>()
        .ok_or(EcsIrClientApplyError::MissingMappings)?;
    let mut removed_physical_count = 0usize;
    for owner in &plan.owners {
        super::super::owner::preflight_owner(world, owner)?;
        if let EntityTarget::Existing(entity) = owner.target
            && (mappings.resolve_inbound(peer, owner.network_id)? != Some(entity)
                || mappings.inbound_state(peer, owner.network_id, InboundEntityDomain::EcsIr)?
                    != Some(InboundEntityLeaseState::Active))
        {
            return Err(EcsIrClientApplyError::CommitInvariant(
                "ownership mapping changed after preparation",
            ));
        }
    }
    for despawn in &plan.despawns {
        if mappings.resolve_inbound(peer, despawn.network_id)? != Some(despawn.entity)
            || mappings.inbound_state(peer, despawn.network_id, InboundEntityDomain::EcsIr)?
                != Some(despawn.lease_state)
            || !world.is_alive(despawn.entity)
            || mappings.inbound_release_removes_physical(
                peer,
                despawn.network_id,
                InboundEntityDomain::EcsIr,
            )? != despawn.physical_removed
        {
            return Err(EcsIrClientApplyError::CommitInvariant(
                "despawn target changed after preparation",
            ));
        }
        removed_physical_count += usize::from(despawn.physical_removed);
    }
    preflight_entity_teardown(
        world,
        plan.despawns
            .iter()
            .filter(|despawn| despawn.physical_removed)
            .map(|despawn| despawn.entity),
    )?;

    super::super::nodes::preflight(world, peer, &plan.spawns)?;
    let mut spawn_targets = BTreeMap::new();
    let mut new_spawn_count = 0usize;
    for spawn in &plan.spawns {
        if let Some(dimension) = spawn.node.map(|node| node.dimension) {
            let entity = match spawn.lease {
                SpawnLeasePlan::Asset(entity)
                | SpawnLeasePlan::Reserved(entity)
                | SpawnLeasePlan::ExistingPhysical(entity) => Some(entity),
                SpawnLeasePlan::NewPhysical => None,
            };
            acacia_node::validate_node_initialization(world, entity, dimension)?;
        }
        if spawn_targets
            .insert(spawn.network_id, spawn.lease)
            .is_some()
        {
            return Err(EcsIrClientApplyError::CommitInvariant(
                "spawn plan contains a duplicate network entity",
            ));
        }
        match spawn.lease {
            SpawnLeasePlan::Asset(entity) => {
                if mappings.resolve_inbound(peer, spawn.network_id)?.is_some()
                    || !world.is_alive(entity)
                {
                    return Err(EcsIrClientApplyError::CommitInvariant(
                        "staged asset identity changed",
                    ));
                }
                new_spawn_count += 1;
            }
            SpawnLeasePlan::Reserved(entity)
                if mappings.resolve_inbound(peer, spawn.network_id)? == Some(entity)
                    && mappings.inbound_state(
                        peer,
                        spawn.network_id,
                        InboundEntityDomain::EcsIr,
                    )? == Some(InboundEntityLeaseState::Reserved)
                    && world.is_alive(entity) => {}
            SpawnLeasePlan::Reserved(_) => {
                return Err(EcsIrClientApplyError::CommitInvariant(
                    "reserved spawn changed after preparation",
                ));
            }
            SpawnLeasePlan::ExistingPhysical(entity)
                if mappings.resolve_inbound(peer, spawn.network_id)? == Some(entity)
                    && mappings
                        .inbound_state(peer, spawn.network_id, InboundEntityDomain::EcsIr)?
                        .is_none()
                    && world.is_alive(entity) => {}
            SpawnLeasePlan::ExistingPhysical(_) => {
                return Err(EcsIrClientApplyError::CommitInvariant(
                    "shared physical spawn changed after preparation",
                ));
            }
            SpawnLeasePlan::NewPhysical
                if mappings.resolve_inbound(peer, spawn.network_id)?.is_none() =>
            {
                new_spawn_count += 1;
            }
            SpawnLeasePlan::NewPhysical => {
                return Err(EcsIrClientApplyError::CommitInvariant(
                    "new spawn became mapped after preparation",
                ));
            }
        }
    }
    mappings
        .check_capacity(peer, new_spawn_count.saturating_sub(removed_physical_count))
        .map_err(|_| {
            EcsIrClientApplyError::CommitInvariant(
                "network entity capacity changed after preparation",
            )
        })?;

    for entity_plan in plan.entities.iter().chain(
        plan.despawns
            .iter()
            .filter_map(|despawn| despawn.cleanup.as_ref()),
    ) {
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
) -> Result<(), EcsIrClientApplyError> {
    let (target_entity, target_is_new_physical) = match entity_plan.target {
        EntityTarget::Existing(entity) => {
            if mappings.resolve_inbound(peer, entity_plan.network_id)? != Some(entity)
                || mappings.inbound_state(
                    peer,
                    entity_plan.network_id,
                    InboundEntityDomain::EcsIr,
                )? != Some(InboundEntityLeaseState::Active)
                || !world.is_alive(entity)
            {
                return Err(EcsIrClientApplyError::CommitInvariant(
                    "entity plan target changed after preparation",
                ));
            }
            (Some(entity), false)
        }
        EntityTarget::Spawn {
            network_id,
            existing,
            ..
        } => {
            if network_id != entity_plan.network_id {
                return Err(EcsIrClientApplyError::CommitInvariant(
                    "entity plan spawn identity changed after preparation",
                ));
            }
            let lease =
                spawn_targets
                    .get(&network_id)
                    .ok_or(EcsIrClientApplyError::CommitInvariant(
                        "entity plan references an absent spawn",
                    ))?;
            let entity = match lease {
                SpawnLeasePlan::Asset(entity)
                | SpawnLeasePlan::Reserved(entity)
                | SpawnLeasePlan::ExistingPhysical(entity) => Some(*entity),
                SpawnLeasePlan::NewPhysical => None,
            };
            if entity != existing {
                return Err(EcsIrClientApplyError::CommitInvariant(
                    "entity plan reused spawn target changed after preparation",
                ));
            }
            (entity, existing.is_none())
        }
    };
    let store = world
        .get_resource::<ManagedScriptStore>()
        .ok_or(EcsIrClientApplyError::MissingManagedScriptStore)?;
    for storage in &entity_plan.storage_writes {
        let fixed_fields = match &storage.value {
            #[cfg(feature = "native-script-replication")]
            ScriptStorageValue::Native { component, .. } => {
                let present = target_entity
                    .is_some_and(|entity| world.component_added_at(entity, *component).is_some());
                if present == storage.insert {
                    return Err(EcsIrClientApplyError::CommitInvariant(
                        "native script storage changed after preparation",
                    ));
                }
                continue;
            }
            ScriptStorageValue::Managed { fixed_fields, .. } => fixed_fields,
        };
        let existing = target_entity
            .and_then(|entity| store.get(entity, ScriptTypeId(storage.script_type_id)));
        if storage.insert {
            if existing.is_some() {
                return Err(EcsIrClientApplyError::CommitInvariant(
                    "new script storage appeared after preparation",
                ));
            }
        } else if existing.is_none_or(|entry| entry.fixed_fields().len() != fixed_fields.len()) {
            return Err(EcsIrClientApplyError::CommitInvariant(
                "existing script storage changed after preparation",
            ));
        }
    }
    for removal in &entity_plan.removals {
        let Some(entity) = target_entity else {
            return Err(EcsIrClientApplyError::CommitInvariant(
                "new entity cannot remove script storage",
            ));
        };
        let present = removal.native_component.map_or_else(
            || store.contains(entity, ScriptTypeId(removal.script_type_id)),
            |component| world.component_added_at(entity, component).is_some(),
        );
        if !present {
            return Err(EcsIrClientApplyError::CommitInvariant(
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
            if target_is_new_physical {
                return Err(EcsIrClientApplyError::CommitInvariant(
                    "new spawn unexpectedly has a reference-table base",
                ));
            }
            let entity = target_entity.ok_or(EcsIrClientApplyError::CommitInvariant(
                "new spawn unexpectedly has a reference-table base",
            ))?;
            let live = world.get_component::<ScriptReferenceTable>(entity).ok_or(
                EcsIrClientApplyError::CommitInvariant(
                    "reference table disappeared after preparation",
                ),
            )?;
            if live.owner() != owner
                || live.revision() != revision
                || live.graph_revision() != graph_revision
                || live.entity() != references.staged.entity()
            {
                return Err(EcsIrClientApplyError::CommitInvariant(
                    "reference table changed after preparation",
                ));
            }
        }
        None => {
            if references.remove_component {
                return Err(EcsIrClientApplyError::CommitInvariant(
                    "new reference table cannot be removed",
                ));
            }
            if target_is_new_physical {
                if references.staged.entity().is_some()
                    || target_entity.is_some_and(|entity| {
                        world
                            .get_component::<ScriptReferenceTable>(entity)
                            .is_some()
                    })
                {
                    return Err(EcsIrClientApplyError::CommitInvariant(
                        "new reference table target changed after preparation",
                    ));
                }
            } else {
                let entity = target_entity.ok_or(EcsIrClientApplyError::CommitInvariant(
                    "existing reference table target disappeared",
                ))?;
                if world
                    .get_component::<ScriptReferenceTable>(entity)
                    .is_some()
                    || references.staged.entity() != Some(entity)
                {
                    return Err(EcsIrClientApplyError::CommitInvariant(
                        "new reference table target changed after preparation",
                    ));
                }
            }
        }
    }
    Ok(())
}
