use acacia_ecs::world::World;
use acacia_scripting_core::dispatch::{OnStartFn, OnUpdateFn, ScriptDispatcher};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::script_fatal;
use acacia_scripting_core::script_host::CallbackMask;
use acacia_scripting_core::script_slot::ScriptSlot;

use super::slots::{collect_sorted_slots, SlotSnapshot};

/// **ScriptDispatch (Update)**: Call `on_start` for unstarted scripts, then
/// `on_update` for all enabled, started scripts. Does NOT set the world
/// pointer; the caller must bracket this with `set_world_ptr`/`clear_world_ptr`.
pub fn dispatch_update(world: &mut World, delta_time: f32) {
    let dispatcher = world.resource::<ScriptDispatcher>();
    let on_start = dispatcher.on_start;
    let on_update = dispatcher.on_update;

    let mut slots = collect_sorted_slots(world);
    dispatch_update_slots(world, &mut slots, delta_time, on_start, on_update);
}

pub(super) fn dispatch_update_slots(
    world: &mut World,
    slots: &mut [SlotSnapshot],
    delta_time: f32,
    on_start: Option<OnStartFn>,
    on_update: Option<OnUpdateFn>,
) {
    // Fire on_start for unstarted scripts.
    for s in slots.iter() {
        if s.enabled != 0 && s.started == 0 {
            let mask = CallbackMask(s.callback_mask);
            if mask.has(CallbackMask::CB_START) {
                if let Some(f) = on_start {
                    script_commands::begin_script_overlay();
                    unsafe { f(s.gc_handle, s.entity_bits) };
                    script_commands::end_script_overlay();
                    script_fatal::bail_if_fatal();
                }
            }
        }
    }

    // Mark scripts as started in ECS.
    for s in slots.iter_mut() {
        if s.enabled != 0 && s.started == 0 {
            unsafe {
                if let Some(ptr) = world.get_component_ptr_mut_by_id(s.entity, s.component_id) {
                    let slot = &mut *(ptr as *mut ScriptSlot);
                    slot.started = 1;
                    s.started = 1;
                }
            }
        }
    }

    for s in slots {
        if s.enabled != 0 && s.started != 0 {
            let mask = CallbackMask(s.callback_mask);
            if mask.has(CallbackMask::CB_UPDATE) {
                if let Some(f) = on_update {
                    script_commands::begin_script_overlay();
                    unsafe { f(s.gc_handle, s.entity_bits, delta_time) };
                    script_commands::end_script_overlay();
                    script_fatal::bail_if_fatal();
                }
            }
        }
    }
}

/// **ScriptDispatch (FixedUpdate)**: Call `on_fixed_update` for all enabled,
/// started scripts.
pub fn dispatch_fixed_update(world: &mut World, fixed_delta_time: f32) {
    let on_fixed_update = world.resource::<ScriptDispatcher>().on_fixed_update;
    let slots = collect_sorted_slots(world);
    dispatch_fixed_update_slots(world, &slots, fixed_delta_time, on_fixed_update);
}

pub(super) fn dispatch_fixed_update_slots(
    _world: &mut World,
    slots: &[SlotSnapshot],
    fixed_delta_time: f32,
    on_fixed_update: Option<OnUpdateFn>,
) {
    for s in slots {
        if s.enabled != 0 && s.started != 0 {
            let mask = CallbackMask(s.callback_mask);
            if mask.has(CallbackMask::CB_FIXED) {
                if let Some(f) = on_fixed_update {
                    script_commands::begin_script_overlay();
                    unsafe { f(s.gc_handle, s.entity_bits, fixed_delta_time) };
                    script_commands::end_script_overlay();
                    script_fatal::bail_if_fatal();
                }
            }
        }
    }
}

/// **ScriptDispatch (LateUpdate)**: Call `on_late_update` for all enabled,
/// started scripts.
pub fn dispatch_late_update(world: &mut World, delta_time: f32) {
    let on_late_update = world.resource::<ScriptDispatcher>().on_late_update;
    let slots = collect_sorted_slots(world);
    dispatch_late_update_slots(world, &slots, delta_time, on_late_update);
}

pub(super) fn dispatch_late_update_slots(
    _world: &mut World,
    slots: &[SlotSnapshot],
    delta_time: f32,
    on_late_update: Option<OnUpdateFn>,
) {
    for s in slots {
        if s.enabled != 0 && s.started != 0 {
            let mask = CallbackMask(s.callback_mask);
            if mask.has(CallbackMask::CB_LATE) {
                if let Some(f) = on_late_update {
                    script_commands::begin_script_overlay();
                    unsafe { f(s.gc_handle, s.entity_bits, delta_time) };
                    script_commands::end_script_overlay();
                    script_fatal::bail_if_fatal();
                }
            }
        }
    }
}
