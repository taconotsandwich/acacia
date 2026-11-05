use acacia_ecs::world::World;
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::ffi::world_ptr;
use acacia_scripting_core::managed_dispatch::{
    DispatchControlBatch, bail_if_managed_dispatch_failed, dispatch_controls, dispatch_phase,
};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::script_host::CallbackMask;
use acacia_scripting_core::script_packet::{ScriptDispatchControl, ScriptDispatchPhase};

use super::active::dispatch_active_transitions;
use super::batch::{build_signal_batch, build_tick_batch, build_update_batch, mark_started};
use super::guards::{DeferredDispatchGuard, ScriptCommandCommitGuard};
use super::index::{ScriptDispatchIndex, ensure_dispatch_index, refresh_indexed_phase_activity};
use super::slots::ScriptDispatchScratch;

/// Run the script update dispatch with exclusive World access.
///
/// Walks the script slots once, builds the ordered `(gc_handle, ctx)` entry
/// array, and makes ONE managed crossing carrying the whole phase: the managed
/// side loops Start -> Update with per-script exception isolation.
/// `DeferredDispatchGuard` brackets the single call, and the fatal
/// channel is checked once the crossing returns.
pub fn script_update(world: &mut World, delta_time: f32) {
    if world
        .resource::<ScriptDispatcher>()
        .dispatch_packet
        .is_none()
    {
        return;
    }
    if !ensure_dispatch_index(world) || !refresh_indexed_phase_activity(world) {
        return;
    }
    let mut scratch = world
        .remove_resource::<ScriptDispatchScratch>()
        .unwrap_or_default();
    build_update_batch(
        &world.resource::<ScriptDispatchIndex>(),
        &mut scratch.phase_entries,
        &mut scratch.started,
    );
    let command_guard;
    {
        let Some(_world_guard) = world_ptr::enter_world_ptr(world as *mut World) else {
            scratch.phase_entries.clear();
            world.insert_resource(scratch);
            return;
        };
        command_guard = ScriptCommandCommitGuard::enter();
        let _deferred_guard = DeferredDispatchGuard::enter(world);
        bail_if_managed_dispatch_failed(world);
        dispatch_phase(
            world,
            ScriptDispatchPhase::Update,
            delta_time,
            &scratch.phase_entries,
        );
        bail_if_managed_dispatch_failed(world);
    }
    // Mark scripts started only after the crossing survived the fatal check,
    // matching the per-script path: a fatal during the phase panics out before
    // any slot is marked, so nothing is half-started in a halting world.
    mark_started(world, &scratch.started);
    scratch.phase_entries.clear();
    scratch.started.clear();
    world.insert_resource(scratch);
    flush_script_commands(world);
    bail_if_managed_dispatch_failed(world);
    command_guard.commit();
}

pub fn script_active_transitions(world: &mut World) {
    let command_guard;
    {
        let Some(_world_guard) = world_ptr::enter_world_ptr(world as *mut World) else {
            return;
        };
        command_guard = ScriptCommandCommitGuard::enter();
        let _deferred_guard = DeferredDispatchGuard::enter(world);
        bail_if_managed_dispatch_failed(world);
        dispatch_active_transitions(world);
        bail_if_managed_dispatch_failed(world);
    }
    flush_script_commands(world);
    bail_if_managed_dispatch_failed(world);
    command_guard.commit();
}

/// Run the fixed-timestep script dispatch with exclusive World access as one
/// managed crossing.
pub fn script_fixed_update(world: &mut World, fixed_delta_time: f32) {
    dispatch_tick_phase(
        world,
        fixed_delta_time,
        ScriptDispatchPhase::FixedUpdate,
        CallbackMask::CB_FIXED,
    );
}

/// Run the late-update script dispatch with exclusive World access as one
/// managed crossing.
pub fn script_late_update(world: &mut World, delta_time: f32) {
    dispatch_tick_phase(
        world,
        delta_time,
        ScriptDispatchPhase::LateUpdate,
        CallbackMask::CB_LATE,
    );
}

fn dispatch_tick_phase(
    world: &mut World,
    delta_time: f32,
    phase: ScriptDispatchPhase,
    mask_bit: u16,
) {
    if world
        .resource::<ScriptDispatcher>()
        .dispatch_packet
        .is_none()
    {
        return;
    }
    if !ensure_dispatch_index(world) || !refresh_indexed_phase_activity(world) {
        return;
    }
    let mut scratch = world
        .remove_resource::<ScriptDispatchScratch>()
        .unwrap_or_default();
    build_tick_batch(
        &world.resource::<ScriptDispatchIndex>(),
        &mut scratch.phase_entries,
        mask_bit,
    );
    let command_guard;
    {
        let Some(_world_guard) = world_ptr::enter_world_ptr(world as *mut World) else {
            scratch.phase_entries.clear();
            world.insert_resource(scratch);
            return;
        };
        command_guard = ScriptCommandCommitGuard::enter();
        let _deferred_guard = DeferredDispatchGuard::enter(world);
        bail_if_managed_dispatch_failed(world);
        dispatch_phase(world, phase, delta_time, &scratch.phase_entries);
        bail_if_managed_dispatch_failed(world);
    }
    scratch.phase_entries.clear();
    world.insert_resource(scratch);
    flush_script_commands(world);
    bail_if_managed_dispatch_failed(world);
    command_guard.commit();
}

/// Fan one application signal out to every managed script that opted in.
///
/// `control`/`mask_bit` must be a matched application-signal pair. Whether a
/// signal is owed at all is the caller's decision (see
/// `acacia_app::ApplicationSignalCursor`), so this stays a pure dispatch step.
///
/// The batch crosses as one `DispatchControlBatch::Lifecycle` under exclusive
/// world access rather than through the managed lifecycle event graph: an
/// application signal is not per-entity, arrives at most once per frame, and
/// every script's descriptor for these three callbacks is world-exclusive, so a
/// per-type parallel graph would buy nothing.
pub fn script_application_signal(world: &mut World, control: ScriptDispatchControl, mask_bit: u16) {
    debug_assert!(matches!(
        control,
        ScriptDispatchControl::ApplicationQuit
            | ScriptDispatchControl::ApplicationFocusGained
            | ScriptDispatchControl::ApplicationFocusLost
    ));
    if world
        .resource::<ScriptDispatcher>()
        .dispatch_packet
        .is_none()
    {
        return;
    }
    if !ensure_dispatch_index(world) || !refresh_indexed_phase_activity(world) {
        return;
    }
    let mut entries = Vec::new();
    build_signal_batch(
        &world.resource::<ScriptDispatchIndex>(),
        &mut entries,
        mask_bit,
    );
    if entries.is_empty() {
        return;
    }
    let command_guard;
    {
        let Some(_world_guard) = world_ptr::enter_world_ptr(world as *mut World) else {
            return;
        };
        command_guard = ScriptCommandCommitGuard::enter();
        let _deferred_guard = DeferredDispatchGuard::enter(world);
        bail_if_managed_dispatch_failed(world);
        dispatch_controls(
            world,
            &[DispatchControlBatch::Lifecycle { control, entries }],
        );
        bail_if_managed_dispatch_failed(world);
    }
    flush_script_commands(world);
    bail_if_managed_dispatch_failed(world);
    command_guard.commit();
}

/// Run the managed per-frame pump with exclusive World access. This is global
/// managed work, so it runs even when no individual script implements a
/// lifecycle callback.
pub fn script_swap_events(world: &mut World) {
    dispatch_global_control(world, ScriptDispatchControl::PumpEvents);
}

/// Run the managed `FixedStep` input handlers once per fixed step, before the
/// managed fixed updates. Each handler holds a fixed reader, so a world
/// without readers has no handler and sends nothing.
#[cfg(feature = "acacia-input")]
pub(crate) fn script_input_fixed_step(world: &mut World) {
    if !world
        .get_resource::<acacia_input::InputResource>()
        .as_deref()
        .is_some_and(acacia_input::InputResource::has_fixed_readers)
    {
        return;
    }
    dispatch_global_control(world, ScriptDispatchControl::InputFixedStep);
}

#[cfg(feature = "acacia-input")]
pub(crate) fn script_input_providers(world: &mut World) {
    dispatch_global_control(world, ScriptDispatchControl::InputProviders);
}

fn dispatch_global_control(world: &mut World, control: ScriptDispatchControl) {
    if world
        .resource::<ScriptDispatcher>()
        .dispatch_packet
        .is_none()
    {
        return;
    }
    let command_guard;
    {
        let Some(_world_guard) = world_ptr::enter_world_ptr(world as *mut World) else {
            return;
        };
        command_guard = ScriptCommandCommitGuard::enter();
        let _deferred_guard = DeferredDispatchGuard::enter(world);
        bail_if_managed_dispatch_failed(world);
        dispatch_controls(world, &[DispatchControlBatch::Empty(control)]);
        bail_if_managed_dispatch_failed(world);
    }
    flush_script_commands(world);
    bail_if_managed_dispatch_failed(world);
    command_guard.commit();
}

pub(crate) fn flush_script_commands(world: &mut World) {
    script_commands::flush_core_commands(world);
    // A failed accepted command must stop before unrelated domain effects.
    bail_if_managed_dispatch_failed(world);
    crate::domain_commands::flush_domain_commands(world);
}

pub fn discard_script_commands() {
    script_commands::abort_core_commands();
    crate::domain_commands::clear_domain_commands();
}

pub(crate) fn run_script_dispatch_scope(
    world: &mut World,
    callback: impl FnOnce(&mut World),
) -> bool {
    let command_guard;
    let owns_scope;
    let domain_checkpoint;
    {
        let Some(_world_guard) = world_ptr::enter_world_ptr(world as *mut World) else {
            return false;
        };
        command_guard = ScriptCommandCommitGuard::enter();
        owns_scope = !script_commands::is_deferred_for(world as *mut World);
        domain_checkpoint = crate::domain_commands::checkpoint();
        let _deferred_guard = DeferredDispatchGuard::enter(world);
        bail_if_managed_dispatch_failed(world);
        callback(world);
        bail_if_managed_dispatch_failed(world);
    }
    if owns_scope {
        flush_script_commands(world);
    } else {
        crate::domain_commands::defer_after(domain_checkpoint);
    }
    bail_if_managed_dispatch_failed(world);
    command_guard.commit();
    true
}

pub fn run_script_dispatch_scope_dyn(
    world: &mut World,
    callback: &mut dyn FnMut(&mut World),
) -> bool {
    run_script_dispatch_scope(world, callback)
}
