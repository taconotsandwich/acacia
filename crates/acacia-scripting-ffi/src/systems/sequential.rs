use acacia_ecs::world::World;
use acacia_scripting_core::dispatch::ScriptDispatcher;
use acacia_scripting_core::managed_dispatch::{
    DispatchControlBatch, bail_if_managed_dispatch_failed, dispatch_controls, dispatch_phase,
};
use acacia_scripting_core::script_commands;
use acacia_scripting_core::script_host::CallbackMask;
use acacia_scripting_core::script_packet::{ScriptDispatchControl, ScriptDispatchPhase};

use super::active::dispatch_active_transitions;
use super::batch::{build_signal_batch, build_tick_batch, build_update_batch, mark_started};
use super::guards::ScriptDispatchWindow;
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
    let Some(mut window) = ScriptDispatchWindow::open(world) else {
        scratch.phase_entries.clear();
        world.insert_resource(scratch);
        return;
    };
    window.dispatch(|world| {
        bail_if_managed_dispatch_failed(world);
        dispatch_phase(
            world,
            ScriptDispatchPhase::Update,
            delta_time,
            &scratch.phase_entries,
        );
        bail_if_managed_dispatch_failed(world);
    });
    let world = window.world();
    // Mark scripts started only after the crossing survived the fatal check,
    // matching the per-script path: a fatal during the phase panics out before
    // any slot is marked, so nothing is half-started in a halting world.
    mark_started(world, &scratch.started);
    scratch.phase_entries.clear();
    scratch.started.clear();
    world.insert_resource(scratch);
    flush_script_commands(world);
    bail_if_managed_dispatch_failed(world);
    window.commit();
}

pub fn script_active_transitions(world: &mut World) {
    let Some(mut window) = ScriptDispatchWindow::open(world) else {
        return;
    };
    window.dispatch(|world| {
        bail_if_managed_dispatch_failed(world);
        dispatch_active_transitions(world);
        bail_if_managed_dispatch_failed(world);
    });
    flush_script_commands(window.world());
    bail_if_managed_dispatch_failed(window.world());
    window.commit();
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
    let Some(mut window) = ScriptDispatchWindow::open(world) else {
        scratch.phase_entries.clear();
        world.insert_resource(scratch);
        return;
    };
    window.dispatch(|world| {
        bail_if_managed_dispatch_failed(world);
        dispatch_phase(world, phase, delta_time, &scratch.phase_entries);
        bail_if_managed_dispatch_failed(world);
    });
    let world = window.world();
    scratch.phase_entries.clear();
    world.insert_resource(scratch);
    flush_script_commands(world);
    bail_if_managed_dispatch_failed(world);
    window.commit();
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
    let Some(mut window) = ScriptDispatchWindow::open(world) else {
        return;
    };
    window.dispatch(|world| {
        bail_if_managed_dispatch_failed(world);
        dispatch_controls(
            world,
            &[DispatchControlBatch::Lifecycle { control, entries }],
        );
        bail_if_managed_dispatch_failed(world);
    });
    flush_script_commands(window.world());
    bail_if_managed_dispatch_failed(window.world());
    window.commit();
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
fn dispatch_input_fixed_step(world: &mut World) {
    if !world
        .get_resource::<acacia_input::InputResource>()
        .as_deref()
        .is_some_and(acacia_input::InputResource::has_fixed_readers)
    {
        return;
    }
    dispatch_global_control(world, ScriptDispatchControl::InputFixedStep);
}

/// Poll the managed input providers once per frame, before the native poll.
/// Each provider holds an open native context, so a world without one sends
/// nothing. The host's input feature is compile-time and a managed build's
/// packages are per project: a build without input opens no context.
#[cfg(feature = "acacia-input")]
fn dispatch_input_providers(world: &mut World) {
    if !crate::ffi::input::has_open_provider_contexts(world) {
        return;
    }
    dispatch_global_control(world, ScriptDispatchControl::InputProviders);
}

pub fn dispatch_global_control(world: &mut World, control: ScriptDispatchControl) {
    if world
        .resource::<ScriptDispatcher>()
        .dispatch_packet
        .is_none()
    {
        return;
    }
    let Some(mut window) = ScriptDispatchWindow::open(world) else {
        return;
    };
    window.dispatch(|world| {
        bail_if_managed_dispatch_failed(world);
        dispatch_controls(world, &[DispatchControlBatch::Empty(control)]);
        bail_if_managed_dispatch_failed(world);
    });
    flush_script_commands(window.world());
    bail_if_managed_dispatch_failed(window.world());
    window.commit();
}

pub(crate) fn flush_script_commands(world: &mut World) {
    script_commands::flush_core_commands(world);
    // A failed accepted command must stop before unrelated domain effects.
    bail_if_managed_dispatch_failed(world);
    crate::domain_commands::flush_domain_commands(world);
}

/// Abort the pass's buffered script commands, releasing their entity
/// reservations through `world`.
pub fn discard_script_commands(world: &mut World) {
    script_commands::abort_core_commands(world);
    crate::domain_commands::clear_domain_commands();
}

pub(crate) fn run_script_dispatch_scope(
    world: &mut World,
    callback: impl FnOnce(&mut World),
) -> bool {
    let Some(mut window) = ScriptDispatchWindow::open(world) else {
        return false;
    };
    let owns_scope = !script_commands::is_deferred_for(window.world());
    let domain_checkpoint = crate::domain_commands::checkpoint();
    window.dispatch(|world| {
        bail_if_managed_dispatch_failed(world);
        callback(world);
        bail_if_managed_dispatch_failed(world);
    });
    if owns_scope {
        flush_script_commands(window.world());
    } else {
        crate::domain_commands::defer_after(domain_checkpoint);
    }
    bail_if_managed_dispatch_failed(window.world());
    window.commit();
    true
}

pub fn run_script_dispatch_scope_dyn(
    world: &mut World,
    callback: &mut dyn FnMut(&mut World),
) -> bool {
    run_script_dispatch_scope(world, callback)
}

pub(crate) fn script_input_fixed_step(world: &mut World) {
    for hook in registered_system_hooks() {
        if let Some(callback) = hook.fixed_step {
            callback(world);
        }
    }
}

pub fn script_input_providers(world: &mut World) {
    for hook in registered_system_hooks() {
        if let Some(callback) = hook.input_providers {
            callback(world);
        }
    }
}

pub(crate) fn has_fixed_step_hooks() -> bool {
    registered_system_hooks()
        .iter()
        .any(|hook| hook.fixed_step.is_some())
}

fn registered_system_hooks() -> Vec<crate::package_hooks::SystemHooks> {
    static REGISTER: std::sync::Once = std::sync::Once::new();
    REGISTER.call_once(|| {
        #[cfg(feature = "acacia-input")]
        {
            struct InputDispatch;
            crate::package_hooks::register_system_hooks::<InputDispatch>(
                crate::package_hooks::SystemHooks {
                    fixed_step: Some(dispatch_input_fixed_step),
                    input_providers: Some(dispatch_input_providers),
                },
            );
        }
    });
    crate::package_hooks::system_hooks()
}
