mod active;
mod guards;
mod parallel;
mod phase;
mod slots;
mod sync;

use acacia_ecs::world::World;

use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::ffi::world_ptr;
use acacia_scripting_core::script_commands;

pub use active::{dispatch_active_transitions, ScriptActiveStates};
use guards::{DeferredDispatchGuard, ManagedScriptFrameGuard};
pub use parallel::{
    script_fixed_update_parallel, script_late_update_parallel, script_update_parallel,
};
pub use phase::{dispatch_fixed_update, dispatch_late_update, dispatch_update};
use phase::{dispatch_fixed_update_slots, dispatch_late_update_slots, dispatch_update_slots};
use slots::{collect_script_slots_into, ScriptDispatchScratch};
pub use sync::{sync_all_from_ecs, sync_all_to_ecs};
use sync::{sync_all_from_ecs_slots, sync_all_to_ecs_slots};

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

#[cfg(test)]
#[path = "systems/tests.rs"]
mod tests;
