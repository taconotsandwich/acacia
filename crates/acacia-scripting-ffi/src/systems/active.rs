use acacia_ecs::world::World;
use acacia_scripting_core::managed_dispatch::{dispatch_controls, DispatchControlBatch};
use acacia_scripting_core::script_host::CallbackMask;
use acacia_scripting_core::script_packet::{DispatchLifecycleEntry, ScriptDispatchControl};

use super::index::{ensure_dispatch_index, ScriptDispatchIndex};
use super::slots::ScriptDispatchScratch;

pub fn dispatch_active_transitions(world: &mut World) {
    if !ensure_dispatch_index(world) {
        return;
    }
    let mut scratch = world
        .remove_resource::<ScriptDispatchScratch>()
        .unwrap_or_default();
    scratch.transitions.clear();
    let mut index = world.remove_resource::<ScriptDispatchIndex>().unwrap();
    index.capture_activity_changes(world);
    index.collect_active_transitions(world, &mut scratch.transitions);
    world.insert_resource(index);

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
