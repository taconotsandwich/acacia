use std::collections::HashSet;

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::world::World;
use acacia_ecs::Resource;
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;

/// Snapshot of a single script slot used for sorted dispatch.
pub(super) struct SlotSnapshot {
    pub(super) entity: Entity,
    pub(super) gc_handle: u64,
    pub(super) entity_bits: u64,
    pub(super) callback_mask: u8,
    pub(super) enabled: u8,
    pub(super) started: u8,
    pub(super) component_id: ComponentTypeId,
    pub(super) execution_order: i32,
    /// Optional field blob ComponentTypeId for [Sync] fields.
    pub(super) field_blob_component_id: Option<ComponentTypeId>,
    /// Total size of the field blob in bytes. Zero when no field blob.
    pub(super) field_blob_size: u32,
    pub(super) active_in_hierarchy: bool,
}

#[derive(Default)]
pub(super) struct ScriptDispatchScratch {
    pub(super) active_slots: Vec<SlotSnapshot>,
    pub(super) all_slots: Vec<SlotSnapshot>,
    pub(super) live: HashSet<(Entity, ComponentTypeId)>,
    pub(super) transitions: Vec<(u64, u64, u8, bool)>,
}

impl Resource for ScriptDispatchScratch {}

/// Collect all script slots from ECS archetype storage, sorted by execution order.
pub(super) fn collect_sorted_slots(world: &World) -> Vec<SlotSnapshot> {
    collect_script_slots(world, true)
}

fn collect_script_slots(world: &World, active_only: bool) -> Vec<SlotSnapshot> {
    let mut slots = Vec::new();
    collect_script_slots_into(world, active_only, &mut slots);
    slots
}

pub(super) fn collect_script_slots_into(
    world: &World,
    active_only: bool,
    all_slots: &mut Vec<SlotSnapshot>,
) {
    all_slots.clear();
    let script_types = match world.get_resource::<ScriptTypeMap>() {
        Some(m) => m,
        None => return,
    };

    for (comp_id, script_type_id) in script_types.iter_script_components().copied() {
        let execution_order = script_types.execution_order(script_type_id);
        let field_blob_component_id = script_types.field_blob_component_id(script_type_id);
        let field_blob_size = {
            let Ok(field_blob_size) = u32::try_from(script_types.field_blob_size(script_type_id))
            else {
                continue;
            };
            field_blob_size
        };

        for (entity, ptr) in world.iter_component_by_id(comp_id) {
            let active_in_hierarchy = world.is_active_in_hierarchy(entity);
            if active_only && !active_in_hierarchy {
                continue;
            }
            let slot = unsafe { &*(ptr as *const ScriptSlot) };
            // Skip pending/neutralized placeholders (e.g. a cloned slot awaiting
            // its fresh managed shell): a zero handle is never a live instance
            // and must never be dispatched to.
            if slot.gc_handle == 0 {
                continue;
            }
            all_slots.push(SlotSnapshot {
                entity,
                gc_handle: slot.gc_handle,
                entity_bits: slot.entity_bits,
                callback_mask: slot.callback_mask,
                enabled: slot.enabled,
                started: slot.started,
                component_id: comp_id,
                execution_order,
                field_blob_component_id,
                field_blob_size,
                active_in_hierarchy,
            });
        }
    }

    all_slots.sort_by_key(|s| s.execution_order);
}
