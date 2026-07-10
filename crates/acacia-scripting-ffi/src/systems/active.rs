use std::collections::HashMap;

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::world::World;
use acacia_ecs::Resource;
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::script_commands;
use acacia_scripting_core::script_fatal;
use acacia_scripting_core::script_host::CallbackMask;

use super::guards::ManagedScriptFrameGuard;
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
    let dispatcher = world.resource::<ScriptDispatcher>();
    let on_enable = dispatcher.on_enable;
    let on_disable = dispatcher.on_disable;
    // Bracket the transition callbacks with the managed frame guard only when
    // transitions actually fired: in steady state this system makes zero
    // managed crossings.
    let _frame_guard =
        ManagedScriptFrameGuard::enter(dispatcher.begin_script_frame, dispatcher.end_script_frame);
    for (gc_handle, entity_bits, callback_mask, active) in scratch.transitions.drain(..) {
        let mask = CallbackMask(callback_mask);
        if active && mask.has(CallbackMask::CB_ON_ENABLE) {
            if let Some(f) = on_enable {
                script_commands::begin_script_overlay();
                unsafe { f(gc_handle, entity_bits) };
                script_commands::end_script_overlay();
                script_fatal::bail_if_fatal();
            }
        } else if !active && mask.has(CallbackMask::CB_ON_DISABLE) {
            if let Some(f) = on_disable {
                script_commands::begin_script_overlay();
                unsafe { f(gc_handle, entity_bits) };
                script_commands::end_script_overlay();
                script_fatal::bail_if_fatal();
            }
        }
    }
    world.insert_resource(scratch);
}
