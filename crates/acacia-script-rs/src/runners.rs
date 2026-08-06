//! The per-stage native-script runners: `Start`, `Update`, `FixedUpdate`,
//! `LateUpdate`.
//!
//! These are the world-exclusive systems that drive a live Rust script's
//! per-frame lifecycle, mirroring the managed (C#) runners one-for-one. Where
//! each runs in the frame is fixed by [`crate::schedule`]. Each is a pure
//! function of `(world, registry)` so it can be driven
//! directly in tests.
//!
//! # Mirroring the managed model
//!
//! - **`Start` is fused into the update runner, not a separate system.** The
//!   managed lifecycle graph runs `PREPARE_UPDATE → Start → START_CHECKPOINT →
//!   Update`, all inside `Phase::Update`. [`run_native_update`] does the same:
//!   a `Start` sub-pass over every unstarted, active instance; a checkpoint that
//!   marks every active instance started; then an `Update` sub-pass. So `Start`
//!   fires exactly once, immediately before that instance's first `Update`, in
//!   the same frame.
//! - **`Start` before the first tick.** `FixedUpdate`/`LateUpdate` fire only for
//!   *started* instances. Because the update runner is what marks instances
//!   started, and it runs after the fixed-update runner but before the
//!   late-update runner within a frame (see [`crate::schedule`]), a script's
//!   first `FixedUpdate` lands the frame *after* it starts, while its first
//!   `LateUpdate` lands the *same* frame - exactly the managed ordering.
//! - **Mask-gating.** A stage runner only ever scans the columns of script types
//!   that implement that stage's callback (plus, for the update runner, any type
//!   with a tick callback, so `FixedUpdate`/`LateUpdate`-only scripts get marked
//!   started). A type without the stage's callback is never even queried -
//!   [`NativeStageReport::columns_scanned`] proves it.
//! - **Enabled-gating.** An instance is skipped unless its entity is
//!   *active in the hierarchy* ([`World::is_active_in_hierarchy`]). This is the
//!   native analogue of the managed `phase_active_in_hierarchy` gate. See the
//!   note on the managed per-script `enabled` flag below.
//! - **Deterministic order.** Script types run in ascending
//!   `(execution_order, script type id)` order - the authored per-type
//!   [`execution_order`](ScriptTypeEntry::execution_order) first (lower runs
//!   earlier, `0` default, mirroring the managed runner's per-type
//!   `execution_order`), the script type id as the stable tiebreak - and
//!   instances within a type run in ascending entity-index order.
//! - **Panic isolation.** Every callback goes through [`invoke_callback`], which
//!   catches a script `panic!`, logs it, and continues - one bad script never
//!   poisons the others in the pass (the C# "Tier 1" policy).
//!
//! # Divergence: the managed per-script `enabled` flag
//!
//! The managed runner gates on `enabled && phase_active_in_hierarchy`, where
//! `enabled` is a per-attachment flag with a runtime FFI setter (`Script.enabled`).
//! A native script has no such runtime-toggleable per-instance flag: its blob
//! column stores only the struct's data, and [`crate::ctx::ScriptCtx::set_enabled`]
//! maps to *node* activeness (a `SetActive` command), not a per-script bit. So the
//! stage runners gate on `is_active_in_hierarchy` alone. The authored per-script
//! `enabled=false` value remains, as at attach, an attach-time `OnEnable` gate
//! only (recorded as the instance's `lifecycle_active` for teardown pairing); it
//! does not independently suppress `Update` on an *active* node. A runtime
//! native scripts therefore expose no separate runtime per-script enable flag.

use acacia_ecs::{ComponentTypeId, Entity, World};
use acacia_scripting_core::script_commands;

use crate::abi::CallbackThunk;
use crate::invoke::{invoke_callback, DeferredScope, FrameTiming};
use crate::lifecycle::{states_mut, NativeScriptStates};
use crate::mask::Callback;
use crate::registry::{NativeScriptRegistry, ScriptTypeEntry};

/// The outcome of one stage-runner pass, for tests and diagnostics.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct NativeStageReport {
    /// How many script-type columns the runner actually scanned. Mask-gated: a
    /// type lacking the stage's callback is never queried, so this is the cheap
    /// proof that gating skips whole columns.
    pub columns_scanned: usize,
    /// How many `Start` callbacks fired (update runner only; always 0 for the
    /// fixed/late runners).
    pub started: usize,
    /// How many stage callbacks (`Update` / `FixedUpdate` / `LateUpdate`) fired
    /// to completion.
    pub invoked: usize,
    /// How many callbacks panicked and were caught + skipped.
    pub panicked: usize,
}

/// Run the native **update** pass: the fused `Start` → checkpoint → `Update`
/// crossing, mirroring the managed lifecycle graph's `Phase::Update` chain.
///
/// A pure function of `(world, registry)`; [`crate::schedule`] fixes where it
/// runs; runtime boot wiring installs it.
pub fn run_native_update(world: &mut World, registry: &NativeScriptRegistry) -> NativeStageReport {
    let mut report = NativeStageReport::default();
    let timing = FrameTiming::read(world);
    let seams = registry.seams();

    let plan = collect_update_plan(world, registry);
    report.columns_scanned = plan.len();

    // One deferred window for the whole pass: structural commands the callbacks
    // issue are buffered and applied at the flush after it closes.
    let scope = DeferredScope::enter();

    // Sub-pass 1 - `Start`, over unstarted active instances (type-major,
    // entity-minor). Fires exactly once per instance.
    for tp in &plan {
        if let Some(start) = tp.start_thunk {
            for &entity in &tp.unstarted {
                if invoke_callback(
                    world,
                    &seams,
                    entity,
                    tp.cid,
                    start,
                    timing,
                    tp.entry.name().as_str(),
                    Callback::Start,
                ) {
                    report.started += 1;
                } else {
                    report.panicked += 1;
                }
            }
        }
    }

    // Checkpoint - mark *every* active instance of a tick type started. This is
    // the managed `START_CHECKPOINT`: it advances `FixedUpdate`/`LateUpdate`-only
    // scripts (which never enter the `Start`/`Update` sub-passes) and ensures a
    // just-started instance is `started` before its first `Update` below.
    {
        let states = states_mut(world);
        for tp in &plan {
            for &entity in &tp.active {
                states.mark_started(entity, tp.cid);
            }
        }
    }

    // Sub-pass 2 - `Update`, over every active instance (all now started).
    for tp in &plan {
        if let Some(update) = tp.update_thunk {
            for &entity in &tp.active {
                if invoke_callback(
                    world,
                    &seams,
                    entity,
                    tp.cid,
                    update,
                    timing,
                    tp.entry.name().as_str(),
                    Callback::Update,
                ) {
                    report.invoked += 1;
                } else {
                    report.panicked += 1;
                }
            }
        }
    }

    drop(scope);
    script_commands::flush_core_commands(world);
    report
}

/// Run the native **fixed-update** pass. Gated on active-in-hierarchy *and*
/// started, so a script's first `FixedUpdate` never precedes its `Start`.
pub fn run_native_fixed_update(
    world: &mut World,
    registry: &NativeScriptRegistry,
) -> NativeStageReport {
    run_tick_stage(world, registry, Callback::FixedUpdate)
}

/// Run the native **late-update** pass. Gated identically to the fixed-update
/// pass; runs after the update runner within a frame, so a freshly-started
/// script gets its first `LateUpdate` the same frame it starts.
pub fn run_native_late_update(
    world: &mut World,
    registry: &NativeScriptRegistry,
) -> NativeStageReport {
    run_tick_stage(world, registry, Callback::LateUpdate)
}

/// The shared `FixedUpdate`/`LateUpdate` driver: fire `cb` for every active,
/// started instance of a type that implements it.
fn run_tick_stage(
    world: &mut World,
    registry: &NativeScriptRegistry,
    cb: Callback,
) -> NativeStageReport {
    let mut report = NativeStageReport::default();
    let timing = FrameTiming::read(world);
    let seams = registry.seams();

    let plan = collect_tick_plan(world, registry, cb);
    report.columns_scanned = plan.len();

    let scope = DeferredScope::enter();
    for tp in &plan {
        for &entity in &tp.entities {
            if invoke_callback(
                world,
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
    drop(scope);
    script_commands::flush_core_commands(world);
    report
}

/// One script type's update-runner plan: the thunks it implements plus its
/// active instances (`active`) and the subset still needing `Start`
/// (`unstarted`), each in ascending entity-index order.
struct UpdateTypePlan<'a> {
    entry: &'a ScriptTypeEntry,
    cid: ComponentTypeId,
    start_thunk: Option<CallbackThunk>,
    update_thunk: Option<CallbackThunk>,
    active: Vec<Entity>,
    unstarted: Vec<Entity>,
}

/// One script type's tick-runner (`FixedUpdate`/`LateUpdate`) plan: its stage
/// thunk and the active, started instances that will receive it.
struct TickTypePlan<'a> {
    entry: &'a ScriptTypeEntry,
    cid: ComponentTypeId,
    thunk: CallbackThunk,
    entities: Vec<Entity>,
}

/// Build the update-runner plan: every script type with *any* tick callback
/// (`Start`/`Update`/`FixedUpdate`/`LateUpdate`) that has a registered column,
/// sorted by `(execution_order, script type id)`, each with its active
/// instances resolved.
fn collect_update_plan<'a>(
    world: &World,
    registry: &'a NativeScriptRegistry,
) -> Vec<UpdateTypePlan<'a>> {
    let mut types: Vec<&ScriptTypeEntry> = registry
        .iter()
        // Exclusive types only: a *declared* type (resolved access present) is
        // driven by its own access-carrying parallel node ([`crate::parallel`]),
        // so this world-exclusive runner must skip it or it would run twice.
        .filter(|e| {
            has_tick_callback(e) && e.component_type_id().is_some() && e.resolved_access().is_none()
        })
        .collect();
    types.sort_by_key(|e| (e.execution_order(), e.type_id().0));

    let states = world.get_resource::<NativeScriptStates>();
    types
        .into_iter()
        .map(|entry| {
            let cid = entry.component_type_id().expect("filtered to Some above");
            let active = active_instances(world, cid);
            let unstarted = active
                .iter()
                .copied()
                .filter(|&e| !states.is_some_and(|s| s.is_started(e, cid)))
                .collect();
            UpdateTypePlan {
                entry,
                cid,
                start_thunk: entry.callback(Callback::Start),
                update_thunk: entry.callback(Callback::Update),
                active,
                unstarted,
            }
        })
        .collect()
}

/// Build a tick-runner plan for `cb`: every script type implementing `cb` with a
/// registered column, sorted by `(execution_order, script type id)`, each with
/// its active *and started* instances.
fn collect_tick_plan<'a>(
    world: &World,
    registry: &'a NativeScriptRegistry,
    cb: Callback,
) -> Vec<TickTypePlan<'a>> {
    let mut types: Vec<(&ScriptTypeEntry, CallbackThunk, ComponentTypeId)> = registry
        .iter()
        // Exclusive types only (see `collect_update_plan`): declared types tick
        // through their own parallel nodes ([`crate::parallel`]).
        .filter(|e| e.resolved_access().is_none())
        .filter_map(|e| Some((e, e.callback(cb)?, e.component_type_id()?)))
        .collect();
    types.sort_by_key(|(e, _, _)| (e.execution_order(), e.type_id().0));

    let states = world.get_resource::<NativeScriptStates>();
    types
        .into_iter()
        .map(|(entry, thunk, cid)| {
            let entities = active_instances(world, cid)
                .into_iter()
                .filter(|&e| states.is_some_and(|s| s.is_started(e, cid)))
                .collect();
            TickTypePlan {
                entry,
                cid,
                thunk,
                entities,
            }
        })
        .collect()
}

/// The active-in-hierarchy instances in column `cid`, ascending by entity index.
fn active_instances(world: &World, cid: ComponentTypeId) -> Vec<Entity> {
    let mut entities: Vec<Entity> = world
        .iter_component_by_id(cid)
        .map(|(entity, _)| entity)
        .collect();
    entities.sort_by_key(|e| e.index());
    entities.retain(|&e| world.is_active_in_hierarchy(e));
    entities
}

/// Whether a script type implements at least one per-frame tick callback, and so
/// needs the update runner to advance its `started` bookkeeping.
fn has_tick_callback(entry: &ScriptTypeEntry) -> bool {
    entry.callback(Callback::Start).is_some()
        || entry.callback(Callback::Update).is_some()
        || entry.callback(Callback::FixedUpdate).is_some()
        || entry.callback(Callback::LateUpdate).is_some()
}

#[cfg(test)]
#[path = "runners/tests.rs"]
mod tests;
