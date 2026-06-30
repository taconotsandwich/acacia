mod active;
mod guards;
mod phase;
mod slots;
mod sync;

use acacia_ecs::script_host::CallbackMask;
use acacia_ecs::world::World;

use acacia_scripting_core::dispatch::{OnSyncFromEcsFn, OnSyncToEcsFn, ScriptDispatcher};
use acacia_scripting_core::ffi::world_ptr;
use acacia_scripting_core::script_commands;

pub use active::{dispatch_active_transitions, ScriptActiveStates};
use guards::{DeferredDispatchGuard, ManagedScriptFrameGuard, WorldPtr};
pub use phase::{dispatch_fixed_update, dispatch_late_update, dispatch_update};
use phase::{dispatch_fixed_update_slots, dispatch_late_update_slots, dispatch_update_slots};
use slots::{collect_script_slots_into, ScriptDispatchScratch, SlotSnapshot};
pub use sync::{sync_all_from_ecs, sync_all_to_ecs};
use sync::{
    sync_all_from_ecs_slots, sync_all_to_ecs_slots, sync_one_from_ecs_raw, sync_one_to_ecs_raw,
};

// ---------------------------------------------------------------------------
// Composed dispatch entry points
// ---------------------------------------------------------------------------

/// Run the script update dispatch with exclusive World access.
///
/// Composes the three phases: SyncIn -> Dispatch(Start+Update) -> SyncOut.
/// The thread-local World pointer is set for the duration of the call.
pub fn script_update(world: &mut World, delta_time: f32) {
    let mut scratch = world
        .remove_resource::<ScriptDispatchScratch>()
        .unwrap_or_default();
    collect_script_slots_into(world, true, &mut scratch.active_slots);
    let dispatcher = world.resource::<ScriptDispatcher>();
    let on_start = dispatcher.on_start;
    let on_update = dispatcher.on_update;
    let on_sync_from_ecs = dispatcher.on_sync_from_ecs;
    let on_sync_to_ecs = dispatcher.on_sync_to_ecs;
    let begin_script_frame = dispatcher.begin_script_frame;
    let end_script_frame = dispatcher.end_script_frame;
    {
        let Some(_world_guard) = world_ptr::enter_world_ptr(world as *mut World) else {
            world.insert_resource(scratch);
            return;
        };
        let _deferred_guard = DeferredDispatchGuard::enter();
        let _managed_frame_guard =
            ManagedScriptFrameGuard::enter(begin_script_frame, end_script_frame);
        sync_all_from_ecs_slots(world, &scratch.active_slots, on_sync_from_ecs);
        dispatch_update_slots(
            world,
            &mut scratch.active_slots,
            delta_time,
            on_start,
            on_update,
        );
        sync_all_to_ecs_slots(world, &scratch.active_slots, on_sync_to_ecs);
    }
    world.insert_resource(scratch);
    script_commands::flush_core_commands(world);
    crate::domain_commands::flush_domain_commands(world);
    script_commands::flush_world_commands(world);
}

pub fn script_active_transitions(world: &mut World) {
    let dispatcher = world.resource::<ScriptDispatcher>();
    let begin_script_frame = dispatcher.begin_script_frame;
    let end_script_frame = dispatcher.end_script_frame;
    {
        let Some(_world_guard) = world_ptr::enter_world_ptr(world as *mut World) else {
            return;
        };
        let _deferred_guard = DeferredDispatchGuard::enter();
        let _managed_frame_guard =
            ManagedScriptFrameGuard::enter(begin_script_frame, end_script_frame);
        dispatch_active_transitions(world);
    }
    script_commands::flush_core_commands(world);
    crate::domain_commands::flush_domain_commands(world);
    script_commands::flush_world_commands(world);
}

/// Run the fixed-timestep script dispatch with exclusive World access.
///
/// Composes the three phases: SyncIn -> Dispatch(FixedUpdate) -> SyncOut.
/// Returns immediately if no `on_fixed_update` callback is registered.
pub fn script_fixed_update(world: &mut World, fixed_delta_time: f32) {
    if world
        .resource::<ScriptDispatcher>()
        .on_fixed_update
        .is_none()
    {
        return;
    }
    let mut scratch = world
        .remove_resource::<ScriptDispatchScratch>()
        .unwrap_or_default();
    collect_script_slots_into(world, true, &mut scratch.active_slots);
    let dispatcher = world.resource::<ScriptDispatcher>();
    let on_fixed_update = dispatcher.on_fixed_update;
    let on_sync_from_ecs = dispatcher.on_sync_from_ecs;
    let on_sync_to_ecs = dispatcher.on_sync_to_ecs;
    let begin_script_frame = dispatcher.begin_script_frame;
    let end_script_frame = dispatcher.end_script_frame;
    {
        let Some(_world_guard) = world_ptr::enter_world_ptr(world as *mut World) else {
            world.insert_resource(scratch);
            return;
        };
        let _deferred_guard = DeferredDispatchGuard::enter();
        let _managed_frame_guard =
            ManagedScriptFrameGuard::enter(begin_script_frame, end_script_frame);
        sync_all_from_ecs_slots(world, &scratch.active_slots, on_sync_from_ecs);
        dispatch_fixed_update_slots(
            world,
            &scratch.active_slots,
            fixed_delta_time,
            on_fixed_update,
        );
        sync_all_to_ecs_slots(world, &scratch.active_slots, on_sync_to_ecs);
    }
    world.insert_resource(scratch);
    script_commands::flush_core_commands(world);
    crate::domain_commands::flush_domain_commands(world);
    script_commands::flush_world_commands(world);
}

/// Run the late-update script dispatch with exclusive World access.
///
/// Composes the three phases: SyncIn -> Dispatch(LateUpdate) -> SyncOut.
/// Returns immediately if no `on_late_update` callback is registered.
pub fn script_late_update(world: &mut World, delta_time: f32) {
    if world
        .resource::<ScriptDispatcher>()
        .on_late_update
        .is_none()
    {
        return;
    }
    let mut scratch = world
        .remove_resource::<ScriptDispatchScratch>()
        .unwrap_or_default();
    collect_script_slots_into(world, true, &mut scratch.active_slots);
    let dispatcher = world.resource::<ScriptDispatcher>();
    let on_late_update = dispatcher.on_late_update;
    let on_sync_from_ecs = dispatcher.on_sync_from_ecs;
    let on_sync_to_ecs = dispatcher.on_sync_to_ecs;
    let begin_script_frame = dispatcher.begin_script_frame;
    let end_script_frame = dispatcher.end_script_frame;
    {
        let Some(_world_guard) = world_ptr::enter_world_ptr(world as *mut World) else {
            world.insert_resource(scratch);
            return;
        };
        let _deferred_guard = DeferredDispatchGuard::enter();
        let _managed_frame_guard =
            ManagedScriptFrameGuard::enter(begin_script_frame, end_script_frame);
        sync_all_from_ecs_slots(world, &scratch.active_slots, on_sync_from_ecs);
        dispatch_late_update_slots(world, &scratch.active_slots, delta_time, on_late_update);
        sync_all_to_ecs_slots(world, &scratch.active_slots, on_sync_to_ecs);
    }
    world.insert_resource(scratch);
    script_commands::flush_core_commands(world);
    crate::domain_commands::flush_domain_commands(world);
    script_commands::flush_world_commands(world);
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
    script_commands::flush_core_commands(world);
    crate::domain_commands::flush_domain_commands(world);
    script_commands::flush_world_commands(world);
}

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
    script_update(world, delta_time);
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

#[cfg(test)]
#[path = "systems/tests.rs"]
mod tests;
