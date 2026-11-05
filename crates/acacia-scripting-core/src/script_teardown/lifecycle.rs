use acacia_core::__private::collections::HashSet;
use alloc::vec;
use alloc::vec::Vec;

use acacia_core::Entity;
use acacia_ecs::world::World;

use crate::ManagedScriptStore;
use crate::managed_dispatch::{DispatchControlBatch, dispatch_controls};
use crate::script_packet::{DispatchLifecycleEntry, ScriptDispatchControl};
use crate::script_type_map::ScriptTypeMap;

use super::retirement::{with_script_attachment_retiring, with_script_entity_retiring};

struct TeardownSlot {
    gc_handle: u64,
    entity_bits: u64,
    script_type_id: u64,
    was_lifecycle_active: bool,
    execution_order: i32,
    registration_index: u32,
}

pub struct EntityScriptTeardown {
    disable: Vec<DispatchLifecycleEntry>,
    destroy: Vec<DispatchLifecycleEntry>,
}

impl EntityScriptTeardown {
    pub fn is_empty(&self) -> bool {
        self.destroy.is_empty()
    }

    pub fn into_entries(self) -> (Vec<DispatchLifecycleEntry>, Vec<DispatchLifecycleEntry>) {
        (self.disable, self.destroy)
    }
}

/// Fire managed teardown (`OnDisable` then destroy/release) for every script
/// attached to `entity`, immediately before the entity is despawned.
///
/// Call this while holding `&mut World` at the despawn site, *before* the
/// entity's storage is removed. Safe no-op when the managed runtime is absent or
/// the entity has no scripts.
pub fn fire_entity_script_teardown(world: &mut World, entity: Entity) {
    let teardown = collect_entity_script_teardown(world, entity);
    if teardown.is_empty() {
        return;
    }
    with_script_entity_retiring(world, entity, move |world| {
        dispatch_entity_script_teardown(world, teardown);
    });
}

pub fn fire_script_teardown(world: &mut World, entity: Entity, script_type_id: u64) {
    let script_type_id = crate::ScriptTypeId(script_type_id);
    let stored = {
        let Some(store) = world.get_resource::<ManagedScriptStore>() else {
            return;
        };
        store.get(entity, script_type_id).map(|stored| {
            let slot = *stored.slot();
            (
                DispatchLifecycleEntry {
                    gc_handle: slot.gc_handle,
                    entity_bits: slot.entity_bits,
                    script_type_id: script_type_id.0,
                },
                stored.attachment_identity(),
                stored.is_lifecycle_active(),
            )
        })
    };
    let Some((entry, attachment_identity, was_lifecycle_active)) = stored else {
        return;
    };
    if entry.gc_handle == 0 {
        return;
    }

    with_script_attachment_retiring(
        world,
        entity,
        script_type_id,
        attachment_identity,
        move |world| {
            dispatch_entity_script_teardown(
                world,
                EntityScriptTeardown {
                    disable: was_lifecycle_active.then_some(entry).into_iter().collect(),
                    destroy: vec![entry],
                },
            );
        },
    );
}

fn dispatch_entity_script_teardown(world: &mut World, teardown: EntityScriptTeardown) {
    let (disable, destroy) = teardown.into_entries();
    let mut controls = Vec::with_capacity(2);
    if !disable.is_empty() {
        controls.push(DispatchControlBatch::Lifecycle {
            control: ScriptDispatchControl::Disable,
            entries: disable,
        });
    }
    controls.push(DispatchControlBatch::Lifecycle {
        control: ScriptDispatchControl::Destroy,
        entries: destroy,
    });
    if !dispatch_controls(world, &controls) {
        panic!("managed script teardown dispatch was rejected");
    }
}

pub fn collect_entity_script_teardown(world: &World, entity: Entity) -> EntityScriptTeardown {
    let Some(store) = world.get_resource::<ManagedScriptStore>() else {
        return EntityScriptTeardown {
            disable: Vec::new(),
            destroy: Vec::new(),
        };
    };
    let mut pending: Vec<TeardownSlot> = Vec::new();
    let mut registered = HashSet::new();
    if let Some(type_map) = world.get_resource::<ScriptTypeMap>() {
        for script_type_id in type_map.iter_script_types() {
            let Some(entry) = store.get(entity, *script_type_id) else {
                continue;
            };
            registered.insert(*script_type_id);
            let slot = *entry.slot();
            if slot.gc_handle == 0 {
                continue;
            }
            pending.push(TeardownSlot {
                gc_handle: slot.gc_handle,
                entity_bits: slot.entity_bits,
                script_type_id: script_type_id.0,
                was_lifecycle_active: entry.is_lifecycle_active(),
                execution_order: type_map.execution_order(*script_type_id),
                registration_index: type_map
                    .dispatch_registration_index(*script_type_id)
                    .expect("iterated script type has a registration index"),
            });
        }
    }
    for (script_type_id, entry) in store.scripts_for_entity(entity) {
        if registered.contains(&script_type_id) {
            continue;
        }
        let slot = *entry.slot();
        if slot.gc_handle == 0 {
            continue;
        }
        pending.push(TeardownSlot {
            gc_handle: slot.gc_handle,
            entity_bits: slot.entity_bits,
            script_type_id: script_type_id.0,
            was_lifecycle_active: entry.is_lifecycle_active(),
            execution_order: 0,
            registration_index: u32::MAX,
        });
    }
    if pending.is_empty() {
        return EntityScriptTeardown {
            disable: Vec::new(),
            destroy: Vec::new(),
        };
    }

    pending.sort_by_key(|slot| {
        (
            slot.execution_order,
            slot.registration_index,
            slot.script_type_id,
        )
    });
    let mut disable = Vec::new();
    let mut destroy = Vec::with_capacity(pending.len());
    for slot in pending {
        let entry = DispatchLifecycleEntry {
            gc_handle: slot.gc_handle,
            entity_bits: slot.entity_bits,
            script_type_id: slot.script_type_id,
        };
        if slot.was_lifecycle_active {
            disable.push(entry);
        }
        destroy.push(entry);
    }
    EntityScriptTeardown { disable, destroy }
}

/// Fire managed teardown for `root` and every descendant, immediately before a
/// recursive despawn of the subtree.
///
/// The full entity set is collected up front so a teardown callback that mutates
/// the hierarchy cannot change which entities are torn down.
pub fn fire_subtree_script_teardown(world: &mut World, root: Entity) {
    let mut entities = vec![root];
    entities.extend(world.collect_descendants(root));
    for entity in entities {
        fire_entity_script_teardown(world, entity);
    }
}
