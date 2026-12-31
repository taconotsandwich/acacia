//! The native application-signal runner: `OnApplicationQuit`,
//! `OnApplicationFocusGained`, `OnApplicationFocusLost`,
//! `OnApplicationSuspended`, `OnApplicationResumed`, `OnLowMemory`.
//!
//! These callbacks are not per-entity events. The host raises each once
//! for the whole process and this runner fans it out to every live instance that
//! opted in, mirroring the managed (C#) application-signal system.
//!
//! # Every type, not just the exclusive ones
//!
//! The per-stage runners in [`crate::runners`] skip *declared* types, because a
//! declared type ticks through its own access-carrying parallel node. There is
//! no such node for an application signal - a signal arrives out of band, at
//! most once per frame, and building a per-type parallel graph for it would buy
//! nothing. So this runner covers **every** registered type, declared included,
//! the way [`crate::teardown`] already does for `OnDisable`/`OnDestroy`.
//!
//! # Gate
//!
//! One gate for every signal, identical to the tick runners' and to the
//! managed `phase_active_in_hierarchy && enabled && started` batch gate:
//! effective (`enabled && is_active_in_hierarchy`) *and* started. A script that
//! has not run its `Start` yet is not yet observing the world, so it is not told
//! the application gained focus or is quitting either.
//!
//! # Where it runs
//!
//! The host installs the runner as a frame-end system keyed by
//! [`crate::schedule::native_script_application_signal_key`] via
//! [`acacia_ecs::Schedule::upsert_frame_end_system`]: it runs in
//! `Phase::PostRender` on rendered frames and via
//! [`acacia_ecs::Schedule::end_unrendered_frame`] on update-only frames, at
//! the end of every frame for two reasons that point the same way:
//!
//! - **Quit lands in the frame it was requested.** The windowing backend checks
//!   for a requested exit immediately after the frame's schedule returns, so a
//!   script that calls `AppExit::request` during `Update` gets its
//!   `on_application_quit` before the process winds down, not one frame that
//!   will never run.
//! - **`Start` has already happened.** The signal cursor consumes an edge once,
//!   so an edge delivered before the update phase would be spent on a frame
//!   where no freshly-attached script is started yet. Running after `Update`
//!   means the scripts that exist this frame are started and can receive it.
//!
//! Teardown is despawn-driven and, at process exit, runs after the schedule, so
//! `on_application_quit` always fires on live state with `OnDisable`/`OnDestroy`
//! still ahead of it.

use alloc::vec::Vec;

use acacia_ecs::{ComponentTypeId, Entity, World};
use acacia_scripting_core::script_commands;

use crate::invoke::{FrameTiming, invoke_callback};
use crate::lifecycle::NativeScriptStates;
use crate::mask::Callback;
use crate::registry::records::CallbackThunk;
use crate::registry::{NativeScriptRegistry, ScriptTypeEntry};
use crate::runners::{NativeStageReport, active_instances};

/// Fire one application signal (`cb`) on every live instance of every type that
/// implements it.
///
/// `cb` must be one of [`Callback::OnApplicationQuit`],
/// [`Callback::OnApplicationFocusGained`],
/// [`Callback::OnApplicationFocusLost`], [`Callback::OnApplicationSuspended`],
/// [`Callback::OnApplicationResumed`] or [`Callback::OnLowMemory`]; the
/// per-frame stage callbacks belong to [`crate::runners`]. Deciding *whether* a signal is owed is the host's job -
/// see `acacia_app::ApplicationSignalCursor` - so this stays a pure function of
/// `(world, registry, cb)` and can be driven directly in tests.
pub fn run_native_application_signal(
    world: &mut World,
    registry: &NativeScriptRegistry,
    cb: Callback,
) -> NativeStageReport {
    debug_assert!(
        matches!(
            cb,
            Callback::OnApplicationQuit
                | Callback::OnApplicationFocusGained
                | Callback::OnApplicationFocusLost
                | Callback::OnApplicationSuspended
                | Callback::OnApplicationResumed
                | Callback::OnLowMemory
        ),
        "run_native_application_signal is only for application-level callbacks"
    );

    let mut report = NativeStageReport::default();
    let timing = FrameTiming::read(world);
    let seams = registry.seams();

    let plan = collect_signal_plan(world, registry, cb);
    report.columns_scanned = plan.len();

    // One deferred window for the whole pass, as in the stage runners: a script
    // that spawns or despawns on the way out has its commands applied at the
    // flush after the pass, never mid-fan-out.
    let owns_deferred_scope = !script_commands::is_deferred_for(world);
    // The scope owns `world` for the pass; every use below reborrows it back.
    let mut scope = script_commands::DeferredWorldScope::enter(world);
    for tp in &plan {
        for &entity in &tp.entities {
            if invoke_callback(
                scope.world(),
                &seams,
                entity,
                tp.cid,
                tp.thunk,
                timing,
                tp.entry.name().as_str(),
                cb,
            ) {
                report.invoked += 1;
            } else {
                report.panicked += 1;
            }
        }
    }
    scope.commit();
    if owns_deferred_scope {
        script_commands::flush_core_commands(world);
    }
    report
}

/// One script type's application-signal plan: its thunk for the signal and the
/// live, started instances that will receive it.
struct SignalTypePlan<'a> {
    entry: &'a ScriptTypeEntry,
    cid: ComponentTypeId,
    thunk: CallbackThunk,
    entities: Vec<Entity>,
}

/// Build the plan for `cb`: every registered type implementing it that has a
/// column, sorted by `(execution_order, script type id)` like the stage runners,
/// each with its effective and started instances in ascending entity order.
#[expect(clippy::disallowed_methods, reason = "the script lifecycle owns script enable state")]
fn collect_signal_plan<'a>(world: &World, registry: &'a NativeScriptRegistry, cb: Callback) -> Vec<SignalTypePlan<'a>> {
    let mut types: Vec<(&ScriptTypeEntry, CallbackThunk, ComponentTypeId)> = registry
        .iter()
        .filter_map(|e| Some((e, e.callback(cb)?, e.component_type_id()?)))
        .collect();
    types.sort_by_key(|(e, _, _)| (e.execution_order(), e.type_id().value()));

    let states = world.get_resource::<NativeScriptStates>();
    types
        .into_iter()
        .map(|(entry, thunk, cid)| {
            let entities = active_instances(world, cid)
                .into_iter()
                .filter(|&e| states.as_ref().is_some_and(|s| s.is_started(e, cid)))
                .filter(|&e| world.is_instance_enabled_by_id(e, cid, 0))
                .collect();
            SignalTypePlan {
                entry,
                cid,
                thunk,
                entities,
            }
        })
        .collect()
}

#[cfg(test)]
#[path = "tests/application/mod.rs"]
mod tests;
