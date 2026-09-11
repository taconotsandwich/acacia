use std::collections::BTreeMap;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_scripting_core::managed_dispatch::{
    dispatch_controls, dispatch_reference_retirements, has_managed_dispatch_callback,
    DispatchControlBatch,
};
use acacia_scripting_core::script_teardown::{
    fire_entity_reference_teardown, fire_entity_script_teardown, fire_script_teardown,
    with_script_entity_retiring, ScriptTeardownObserverInstalled,
};
use acacia_scripting_core::{
    GCHandle, ManagedScriptEntry, ManagedScriptStore, PendingScriptFields, ScriptReferenceTable,
    ScriptSlot, ScriptTypeId,
};

use crate::core::net::ConnectionId;

use super::super::entity::{InboundEntityDomain, NetworkEntityId, NetworkEntityMappings};
use super::entity_bits;
use super::plan::{BatchPlan, EntityPlan, EntityTarget, ScriptStorageValue, SpawnLeasePlan};

mod preflight;
pub(super) use preflight::preflight_commit_batch;

pub(super) fn commit_batch(world: &mut World, peer: ConnectionId, plan: BatchPlan) {
    if !plan.owners.is_empty() {
        super::owner::register_components(world);
    }
    let BatchPlan {
        spawns,
        despawns,
        entities,
        owners,
        has_retirements,
        reference_mapping_updates: _,
        reference_mapping_count: _,
        ownership_updates: _,
        owned_script_count: _,
    } = plan;
    if has_retirements {
        assert!(
            has_managed_dispatch_callback(world),
            "managed reference retirement dispatcher disappeared after commit preflight"
        );
    }
    let no_spawned_entities = BTreeMap::new();
    for mut despawn in despawns {
        let observer_installed = world
            .get_resource::<ScriptTeardownObserverInstalled>()
            .is_some();
        if despawn.physical_removed {
            if !observer_installed {
                with_script_entity_retiring(world, despawn.entity, |world| {
                    fire_entity_script_teardown(world, despawn.entity);
                    world
                        .resource_mut::<ManagedScriptStore>()
                        .remove_entity(despawn.entity);
                    fire_entity_reference_teardown(world, despawn.entity)
                        .expect("reference teardown failed after cleanup preflight");
                    dispatch_controls(
                        world,
                        &[DispatchControlBatch::EntityDestroyed {
                            entity_bits: entity_bits(despawn.entity),
                        }],
                    );
                });
            }
            if !world.despawn(despawn.entity) {
                panic!("despawn target died during teardown");
            }
        } else if let Some(cleanup) = despawn.cleanup.take() {
            commit_entity_plan(world, cleanup, &no_spawned_entities);
        }
        if !despawn.physical_removed {
            super::owner::restore_owner(world, peer, despawn.entity);
        }
        let release = world
            .resource_mut::<NetworkEntityMappings>()
            .release_inbound(peer, despawn.network_id, InboundEntityDomain::EcsIr)
            .expect("despawn mapping changed after commit preflight");
        if release.entity != despawn.entity || release.physical_removed != despawn.physical_removed
        {
            panic!("despawn mapping changed after commit preflight");
        }
    }

    let mut spawned_entities = BTreeMap::new();
    for spawn in &spawns {
        let entity = match spawn.lease {
            SpawnLeasePlan::Asset(entity) => {
                world
                    .resource_mut::<NetworkEntityMappings>()
                    .insert(peer, spawn.network_id, entity, InboundEntityDomain::EcsIr)
                    .expect("staged asset mapping was preflighted");
                entity
            }
            SpawnLeasePlan::Reserved(reserved) => {
                let hydrated = world
                    .resource_mut::<NetworkEntityMappings>()
                    .hydrate_reserved(peer, spawn.network_id, InboundEntityDomain::EcsIr)
                    .expect("reserved spawn changed after commit preflight");
                if hydrated != Some(reserved) {
                    panic!("reserved spawn changed after commit preflight");
                }
                reserved
            }
            SpawnLeasePlan::ExistingPhysical(entity) => {
                if world
                    .resource_mut::<NetworkEntityMappings>()
                    .insert(peer, spawn.network_id, entity, InboundEntityDomain::EcsIr)
                    .is_err()
                {
                    panic!("shared physical spawn lease failed after commit preflight");
                }
                entity
            }
            SpawnLeasePlan::NewPhysical => {
                let entity = world.spawn();
                if world
                    .resource_mut::<NetworkEntityMappings>()
                    .insert(peer, spawn.network_id, entity, InboundEntityDomain::EcsIr)
                    .is_err()
                {
                    world.despawn(entity);
                    panic!("new spawn mapping failed after commit preflight");
                }
                entity
            }
        };
        if let Some(dimension) = spawn.node.map(|node| node.dimension) {
            acacia_node::initialize_node(world, entity, dimension)
                .expect("node initialization changed after commit preflight");
        }
        spawned_entities.insert(spawn.network_id, entity);
    }

    super::nodes::commit(world, peer, &spawns);

    for owner in owners {
        let entity = match owner.target {
            EntityTarget::Existing(entity) => entity,
            EntityTarget::Spawn { network_id, .. } => spawned_entities[&network_id],
        };
        super::owner::commit_owner(world, peer, entity, owner);
    }
    for entity_plan in entities {
        commit_entity_plan(world, entity_plan, &spawned_entities);
    }
}

fn commit_entity_plan(
    world: &mut World,
    entity_plan: EntityPlan,
    spawned_entities: &BTreeMap<NetworkEntityId, Entity>,
) {
    let entity = match entity_plan.target {
        EntityTarget::Existing(entity) => entity,
        EntityTarget::Spawn { network_id, .. } => *spawned_entities
            .get(&network_id)
            .expect("spawned entity is absent after commit preflight"),
    };
    if !world.is_alive(entity) {
        panic!("target entity died during commit");
    }

    for removal in &entity_plan.removals {
        #[cfg(feature = "native-script-replication")]
        if removal.native_component.is_some() {
            let registry = world
                .resource::<super::super::script::NativeScriptReplication>()
                .registry
                .clone();
            acacia_script_rs::detach_native_script(
                world,
                &registry,
                entity,
                ScriptTypeId(removal.script_type_id),
            )
            .expect("native script removal failed after commit preflight");
            continue;
        }
        fire_script_teardown(world, entity, removal.script_type_id);
        world
            .resource_mut::<ManagedScriptStore>()
            .remove(entity, ScriptTypeId(removal.script_type_id))
            .expect("removed script storage disappeared after commit preflight");
        acacia_scripting_core::managed_component::remove(
            world,
            entity,
            ScriptTypeId(removal.script_type_id),
        );
    }
    for storage in &entity_plan.storage_writes {
        if storage.insert {
            acacia_scripting_core::managed_component::attach(
                world,
                entity,
                ScriptTypeId(storage.script_type_id),
                true,
            );
        }
    }
    for storage in entity_plan.storage_writes {
        let (fixed_fields, callback_mask) = match storage.value {
            #[cfg(feature = "native-script-replication")]
            ScriptStorageValue::Native {
                component,
                instance,
            } => {
                world
                    .add_boxed_component_by_id(entity, component, instance)
                    .expect("native script insertion failed after commit preflight");
                continue;
            }
            ScriptStorageValue::Managed {
                fixed_fields,
                callback_mask,
            } => (fixed_fields, callback_mask),
        };
        let store = world.resource_mut::<ManagedScriptStore>();
        let script_type_id = ScriptTypeId(storage.script_type_id);
        if storage.insert {
            let fixed_size = fixed_fields.len();
            let mut slot = ScriptSlot::new(GCHandle(0), entity_bits(entity), callback_mask);
            slot.enabled = u8::from(storage.enabled);
            store
                .insert(
                    entity,
                    script_type_id,
                    ManagedScriptEntry::new(slot, fixed_fields),
                    fixed_size,
                )
                .expect("new script storage insertion failed after commit preflight");
        } else {
            let live_fields = store
                .fixed_fields_mut(entity, script_type_id)
                .expect("existing script storage disappeared after commit preflight");
            assert_eq!(
                live_fields.len(),
                fixed_fields.len(),
                "existing script fixed storage changed after commit preflight"
            );
            live_fields.copy_from_slice(&fixed_fields);
        }
    }
    {
        let store = world.resource_mut::<ManagedScriptStore>();
        if entity_plan.dynamic_changed {
            if let Some(dynamic) = store.dynamic_fields_mut(entity) {
                *dynamic = entity_plan.dynamic;
            } else if !entity_plan.dynamic.is_empty() {
                panic!(
                    "dynamic script storage has no owning managed scripts after commit preflight"
                );
            }
        }
    }
    if entity_plan.pending_changed {
        if entity_plan.pending.is_empty() {
            world.remove_component::<PendingScriptFields>(entity);
        } else {
            world.add_component(entity, entity_plan.pending);
        }
    }

    if let Some(mut references) = entity_plan.references {
        if references.staged.entity().is_none() {
            references
                .staged
                .bind_entity(entity)
                .expect("reference table binding failed after commit preflight");
        }
        if references.remove_component {
            if !world.remove_component::<ScriptReferenceTable>(entity) {
                panic!("reference table disappeared after commit preflight");
            }
        } else if let Some((owner, revision, _)) = references.base {
            let live = world
                .get_component_mut::<ScriptReferenceTable>(entity)
                .expect("reference table disappeared after commit preflight");
            live.commit_staged(owner, revision, references.staged)
                .expect("reference table commit failed after commit preflight");
        } else {
            world.add_component(entity, references.staged);
        }
        if !references.retirements.is_empty()
            && !dispatch_reference_retirements(world, entity_bits(entity), &references.retirements)
        {
            panic!("managed reference retirement dispatcher disappeared during commit");
        }
    }
}
