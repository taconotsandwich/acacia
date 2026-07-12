use std::collections::HashMap;

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::world::World;
use acacia_ecs::Resource;
use acacia_scripting_core::managed_dispatch::{dispatch_controls, DispatchControlBatch};
use acacia_scripting_core::script_host::CallbackMask;
use acacia_scripting_core::script_packet::{DispatchLifecycleEntry, ScriptDispatchControl};

use super::slots::{collect_script_slots_into, ScriptDispatchScratch};

#[derive(Default)]
pub struct ScriptActiveStates {
    pub(super) states: HashMap<(Entity, ComponentTypeId), bool>,
}

impl Resource for ScriptActiveStates {}

pub fn dispatch_active_transitions(world: &mut World) {
    let mut scratch = world
        .remove_resource::<ScriptDispatchScratch>()
        .unwrap_or_default();
    collect_script_slots_into(world, false, &mut scratch.all_slots);
    if world.get_resource::<ScriptActiveStates>().is_none() {
        world.insert_resource(ScriptActiveStates::default());
    }

    scratch.live.clear();
    scratch.transitions.clear();
    {
        let states = world.resource_mut::<ScriptActiveStates>();
        for slot in &scratch.all_slots {
            let key = (slot.entity, slot.component_id);
            scratch.live.insert(key);
            match states.states.insert(key, slot.active_in_hierarchy) {
                Some(previous) if previous != slot.active_in_hierarchy && slot.enabled != 0 => {
                    scratch.transitions.push((
                        slot.gc_handle,
                        slot.entity_bits,
                        slot.script_type_id,
                        slot.callback_mask,
                        slot.active_in_hierarchy,
                    ));
                }
                _ => {}
            }
        }
        states.states.retain(|key, _| scratch.live.contains(key));
    }

    if scratch.transitions.is_empty() {
        world.insert_resource(scratch);
        return;
    }
    let mut controls = Vec::with_capacity(scratch.transitions.len() + 2);
    controls.push(DispatchControlBatch::Empty(
        ScriptDispatchControl::BeginFrame,
    ));
    for (gc_handle, entity_bits, script_type_id, callback_mask, active) in
        scratch.transitions.drain(..)
    {
        let mask = CallbackMask(callback_mask);
        let control = if active && mask.has(CallbackMask::CB_ON_ENABLE) {
            Some(ScriptDispatchControl::Enable)
        } else if !active && mask.has(CallbackMask::CB_ON_DISABLE) {
            Some(ScriptDispatchControl::Disable)
        } else {
            None
        };
        let Some(control) = control else {
            continue;
        };
        let entry = DispatchLifecycleEntry {
            gc_handle,
            entity_bits,
            script_type_id,
        };
        match controls.last_mut() {
            Some(DispatchControlBatch::Lifecycle {
                control: previous,
                entries,
            }) if *previous == control => entries.push(entry),
            _ => controls.push(DispatchControlBatch::Lifecycle {
                control,
                entries: vec![entry],
            }),
        };
    }
    controls.push(DispatchControlBatch::Empty(ScriptDispatchControl::EndFrame));
    dispatch_controls(world, &controls);
    world.insert_resource(scratch);
}
