use acacia_ecs::world::World;
use acacia_scripting_core::dispatch::{OnSyncFromEcsFn, OnSyncToEcsFn, ScriptDispatcher};
use acacia_scripting_core::ffi::world_ptr;
use acacia_scripting_core::script_commands;
use acacia_scripting_core::script_fatal;
use acacia_scripting_core::script_host::CallbackMask;

use super::guards::{DeferredDispatchGuard, ManagedScriptFrameGuard, WorldPtr};
use super::slots::{collect_script_slots_into, ScriptDispatchScratch, SlotSnapshot};
use super::sync::{sync_one_from_ecs_raw, sync_one_to_ecs_raw};

// ---------------------------------------------------------------------------
// Serialized dispatch for compatibility entry points named `*_parallel`.
//
// Script callbacks can call FFI functions backed by `world_ptr::with_world_mut`.
// Running those callbacks concurrently would expose the same `World` pointer
// to multiple threads, so these entry points preserve the existing phase shape
// while dispatching callback work on the caller thread.
// ---------------------------------------------------------------------------

/// Run the script update dispatch through the compatibility parallel entry
/// point. Callback work is currently serialized to keep World FFI access sound.
pub fn script_update_parallel(world: &mut World, delta_time: f32) {
    super::script_update(world, delta_time);
}

/// Run the fixed-timestep compatibility parallel entry point.
/// Callback work is currently serialized to keep World FFI access sound.
pub fn script_fixed_update_parallel(world: &mut World, fixed_delta_time: f32) {
    if world
        .resource::<ScriptDispatcher>()
        .on_fixed_update
        .is_none()
    {
        return;
    }

    let wp = WorldPtr(world as *mut World);

    let dispatcher = world.resource::<ScriptDispatcher>();
    let on_fixed = dispatcher.on_fixed_update;
    let on_sync_from_ecs = dispatcher.on_sync_from_ecs;
    let on_sync_to_ecs = dispatcher.on_sync_to_ecs;
    let begin_script_frame = dispatcher.begin_script_frame;
    let end_script_frame = dispatcher.end_script_frame;

    let mut scratch = world
        .remove_resource::<ScriptDispatchScratch>()
        .unwrap_or_default();
    collect_script_slots_into(world, true, &mut scratch.active_slots);

    {
        let Some(_world_guard) = world_ptr::enter_world_ptr(wp.0) else {
            world.insert_resource(scratch);
            return;
        };
        let _deferred_guard = DeferredDispatchGuard::enter();
        let _managed_frame_guard =
            ManagedScriptFrameGuard::enter(begin_script_frame, end_script_frame);
        dispatch_slots_tick(
            wp,
            &scratch.active_slots,
            on_fixed,
            on_sync_from_ecs,
            on_sync_to_ecs,
            fixed_delta_time,
            CallbackMask::CB_FIXED,
        );
    }
    world.insert_resource(scratch);
    script_commands::flush_core_commands(world);
    crate::domain_commands::flush_domain_commands(world);
    script_commands::flush_world_commands(world);
}

/// Run the late-update compatibility parallel entry point.
/// Callback work is currently serialized to keep World FFI access sound.
pub fn script_late_update_parallel(world: &mut World, delta_time: f32) {
    if world
        .resource::<ScriptDispatcher>()
        .on_late_update
        .is_none()
    {
        return;
    }

    let wp = WorldPtr(world as *mut World);

    let dispatcher = world.resource::<ScriptDispatcher>();
    let on_late = dispatcher.on_late_update;
    let on_sync_from_ecs = dispatcher.on_sync_from_ecs;
    let on_sync_to_ecs = dispatcher.on_sync_to_ecs;
    let begin_script_frame = dispatcher.begin_script_frame;
    let end_script_frame = dispatcher.end_script_frame;

    let mut scratch = world
        .remove_resource::<ScriptDispatchScratch>()
        .unwrap_or_default();
    collect_script_slots_into(world, true, &mut scratch.active_slots);

    {
        let Some(_world_guard) = world_ptr::enter_world_ptr(wp.0) else {
            world.insert_resource(scratch);
            return;
        };
        let _deferred_guard = DeferredDispatchGuard::enter();
        let _managed_frame_guard =
            ManagedScriptFrameGuard::enter(begin_script_frame, end_script_frame);
        dispatch_slots_tick(
            wp,
            &scratch.active_slots,
            on_late,
            on_sync_from_ecs,
            on_sync_to_ecs,
            delta_time,
            CallbackMask::CB_LATE,
        );
    }
    world.insert_resource(scratch);
    script_commands::flush_core_commands(world);
    crate::domain_commands::flush_domain_commands(world);
    script_commands::flush_world_commands(world);
}

/// Dispatch a tick callback (FixedUpdate or LateUpdate) for globally sorted
/// script slots.
fn dispatch_slots_tick(
    wp: WorldPtr,
    slots: &[SlotSnapshot],
    on_tick: Option<acacia_scripting_core::dispatch::OnUpdateFn>,
    on_sync_from_ecs: Option<OnSyncFromEcsFn>,
    on_sync_to_ecs: Option<OnSyncToEcsFn>,
    delta_time: f32,
    mask_bit: u8,
) {
    for s in slots {
        if s.enabled == 0 || s.started == 0 {
            continue;
        }

        unsafe {
            sync_one_from_ecs_raw(wp.0, s, on_sync_from_ecs);
        }
    }

    for s in slots {
        if s.enabled == 0 || s.started == 0 {
            continue;
        }
        let mask = CallbackMask(s.callback_mask);
        if mask.has(mask_bit) {
            if let Some(f) = on_tick {
                script_commands::begin_script_overlay();
                unsafe { f(s.gc_handle, s.entity_bits, delta_time) };
                script_commands::end_script_overlay();
                script_fatal::bail_if_fatal();
            }
        }
    }

    for s in slots {
        if s.enabled == 0 || s.started == 0 {
            continue;
        }
        unsafe {
            sync_one_to_ecs_raw(wp.0, s, on_sync_to_ecs);
        }
    }
}
