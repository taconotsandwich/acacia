use acacia_ecs::world::World;
use acacia_scripting_core::dispatch::{
    ScriptDispatcher, BATCH_PHASE_FIXED_UPDATE, BATCH_PHASE_LATE_UPDATE, BATCH_PHASE_UPDATE,
};
use acacia_scripting_core::ffi::world_ptr;
use acacia_scripting_core::script_commands;
use acacia_scripting_core::script_fatal;
use acacia_scripting_core::script_host::CallbackMask;

use super::active::dispatch_active_transitions;
use super::batch::{build_tick_batch, build_update_batch, mark_started};
use super::guards::DeferredDispatchGuard;
use super::slots::{collect_script_slots_into, ScriptDispatchScratch};

/// Run the script update dispatch with exclusive World access.
///
/// Walks the script slots once, builds the ordered `(gc_handle, ctx)` entry
/// array, and makes ONE managed crossing carrying the whole phase: the managed
/// side loops sync-in -> Start -> Update -> sync-out with per-script exception
/// isolation. `DeferredDispatchGuard` brackets the single call, and the fatal
/// channel is checked once the crossing returns.
pub fn script_update(world: &mut World, delta_time: f32) {
    let Some(dispatch_batch) = world.resource::<ScriptDispatcher>().dispatch_batch else {
        return;
    };
    let mut scratch = world
        .remove_resource::<ScriptDispatchScratch>()
        .unwrap_or_default();
    collect_script_slots_into(world, true, &mut scratch.active_slots);
    build_update_batch(world, &scratch.active_slots, &mut scratch.batch_entries);
    {
        let Some(_world_guard) = world_ptr::enter_world_ptr(world as *mut World) else {
            scratch.batch_entries.clear();
            world.insert_resource(scratch);
            return;
        };
        let _deferred_guard = DeferredDispatchGuard::enter();
        unsafe {
            dispatch_batch(
                scratch.batch_entries.as_ptr(),
                scratch.batch_entries.len() as i32,
                BATCH_PHASE_UPDATE,
                delta_time,
            );
        }
        script_fatal::bail_if_fatal();
    }
    // Mark scripts started only after the crossing survived the fatal check,
    // matching the per-script path: a fatal during the phase panics out before
    // any slot is marked, so nothing is half-started in a halting world.
    mark_started(world, &mut scratch.active_slots);
    scratch.batch_entries.clear();
    world.insert_resource(scratch);
    flush_script_commands(world);
}

pub fn script_active_transitions(world: &mut World) {
    {
        let Some(_world_guard) = world_ptr::enter_world_ptr(world as *mut World) else {
            return;
        };
        let _deferred_guard = DeferredDispatchGuard::enter();
        dispatch_active_transitions(world);
    }
    flush_script_commands(world);
}

/// Run the fixed-timestep script dispatch with exclusive World access as one
/// managed crossing (sync-in -> FixedUpdate -> sync-out on the managed side).
pub fn script_fixed_update(world: &mut World, fixed_delta_time: f32) {
    dispatch_tick_phase(
        world,
        fixed_delta_time,
        BATCH_PHASE_FIXED_UPDATE,
        CallbackMask::CB_FIXED,
    );
}

/// Run the late-update script dispatch with exclusive World access as one
/// managed crossing (sync-in -> LateUpdate -> sync-out on the managed side).
pub fn script_late_update(world: &mut World, delta_time: f32) {
    dispatch_tick_phase(
        world,
        delta_time,
        BATCH_PHASE_LATE_UPDATE,
        CallbackMask::CB_LATE,
    );
}

fn dispatch_tick_phase(world: &mut World, delta_time: f32, phase: u32, mask_bit: u8) {
    let Some(dispatch_batch) = world.resource::<ScriptDispatcher>().dispatch_batch else {
        return;
    };
    let mut scratch = world
        .remove_resource::<ScriptDispatchScratch>()
        .unwrap_or_default();
    collect_script_slots_into(world, true, &mut scratch.active_slots);
    build_tick_batch(
        world,
        &scratch.active_slots,
        &mut scratch.batch_entries,
        mask_bit,
    );
    {
        let Some(_world_guard) = world_ptr::enter_world_ptr(world as *mut World) else {
            scratch.batch_entries.clear();
            world.insert_resource(scratch);
            return;
        };
        let _deferred_guard = DeferredDispatchGuard::enter();
        unsafe {
            dispatch_batch(
                scratch.batch_entries.as_ptr(),
                scratch.batch_entries.len() as i32,
                phase,
                delta_time,
            );
        }
        script_fatal::bail_if_fatal();
    }
    scratch.batch_entries.clear();
    world.insert_resource(scratch);
    flush_script_commands(world);
}

/// Run the managed per-frame pump with exclusive World access. This is global
/// managed work, so it runs even when no individual script implements a
/// lifecycle callback.
pub fn script_swap_events(world: &mut World) {
    let swap_events = world.resource::<ScriptDispatcher>().swap_events;
    let Some(swap_events) = swap_events else {
        return;
    };
    {
        let Some(_world_guard) = world_ptr::enter_world_ptr(world as *mut World) else {
            return;
        };
        let _deferred_guard = DeferredDispatchGuard::enter();
        unsafe { swap_events() };
    }
    flush_script_commands(world);
}

pub(super) fn flush_script_commands(world: &mut World) {
    script_commands::flush_core_commands(world);
    crate::domain_commands::flush_domain_commands(world);
    script_commands::flush_world_commands(world);
}
