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
//!   with a tick callback or an `OnEnable`/`OnDisable`, so tick-only scripts get
//!   marked started and enable-only scripts get their transitions). A type with
//!   none of those is never even queried - [`NativeStageReport::columns_scanned`]
//!   proves it.
//! - **Enabled-gating.** An instance runs only when it is *effective*:
//!   `enabled && is_active_in_hierarchy`, where `enabled` is the per-attachment
//!   flag ([`crate::lifecycle`]) - authored on the node file, runtime-toggleable
//!   through [`ScriptCtx::set_script_enabled`](crate::ctx::ScriptCtx::set_script_enabled) -
//!   and `is_active_in_hierarchy` is node activeness
//!   ([`World::is_active_in_hierarchy`]). That is the managed
//!   `enabled && phase_active_in_hierarchy` gate, both halves of it.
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
//! # `OnEnable` / `OnDisable`: where the toggle lands
//!
//! A script toggle fires its instance's enable/disable callback at the barrier
//! that lands it ([`crate::transitions`]): when the exclusive callback that
//! issued it returns, before the next script callback, or at a declared node's
//! flush. Managed `Script.enabled` fires inside the setter; the native mirror
//! fires when the toggling callback returns, the first point its own component
//! borrow allows.
//!
//! The transition sub-pass at the head of [`run_native_update`] is the
//! catch-all for every other way an instance can cross the gate: an engine-side
//! write to the enable bit, the node being (de)activated in the hierarchy, an
//! authored-disabled instance later enabled, and a runtime clone (which carries
//! no lifecycle entry, so it reads as enabled and not lifecycle-active, and
//! takes its `OnEnable` on the first update pass that sees it - exactly as if it
//! had attached enabled). It diffs each instance's effective gate against the
//! `lifecycle_active` bit its last transition recorded and fires the callback
//! the divergence calls for. Both paths advance the bit even for a type
//! implementing neither callback, so the bookkeeping teardown pairs against
//! stays current. Instances that stopped being effective are skipped
//! immediately - the gate is evaluated per dispatch, never cached.

use alloc::vec::Vec;

use acacia_ecs::{Active, ActivityPolicyKind, ComponentTypeId, Entity, IncludeInactive, World};
use acacia_scripting_core::script_commands;

use crate::invoke::{invoke_callback, FrameTiming};
use crate::lifecycle::{states_mut, NativeScriptStates};
use crate::mask::Callback;
use crate::registry::records::CallbackThunk;
use crate::registry::{NativeScriptRegistry, ScriptTypeEntry};
use crate::transitions::{self, ColumnTransitions};

/// The outcome of one stage-runner pass, for tests and diagnostics.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct NativeStageReport {
    /// How many script-type columns the runner actually scanned. Mask-gated: a
    /// type lacking the stage's callback is never queried, so this is the cheap
    /// proof that gating skips whole columns.
    pub columns_scanned: usize,
    /// How many `OnEnable`/`OnDisable` callbacks the head transition sub-pass
    /// fired to completion (update runner only; always 0 for the fixed/late
    /// runners). A toggle's callback fires where the toggle lands and is not
    /// counted here. Counts only callbacks that actually ran: an instance whose
    /// type implements neither still gets its `lifecycle_active` bit advanced,
    /// silently.
    pub transitioned: usize,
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
#[expect(
    clippy::disallowed_methods,
    reason = "the script lifecycle owns script enable state"
)]
pub fn run_native_update(world: &mut World, registry: &NativeScriptRegistry) -> NativeStageReport {
    let mut report = NativeStageReport::default();
    let timing = FrameTiming::read(world);
    let seams = registry.seams();

    let plan = collect_update_plan(world, registry);
    report.columns_scanned = plan.len();

    // One deferred window for the whole pass: structural commands the callbacks
    // issue are buffered and applied at the flush after it closes.
    let owns_deferred_scope = !script_commands::is_deferred_for(world as *mut World);
    // The scope owns `world` for the pass; every use below reborrows it back.
    let mut scope = script_commands::DeferredWorldScope::enter(world);

    // Sub-pass 0 - enable/disable transitions, for every instance whose effective
    // gate diverged from the bit its last transition recorded (type-major,
    // entity-minor). Re-settled at dispatch, so an instance an earlier transition
    // callback already toggled into line fires nothing more.
    for tp in &plan {
        for &entity in &tp.transitions {
            match transitions::settle(
                scope.world(),
                &seams,
                timing,
                entity,
                tp.cid,
                tp.transitions_of,
            ) {
                Some(true) => report.transitioned += 1,
                Some(false) => report.panicked += 1,
                None => {}
            }
        }
    }

    // Sub-pass 1 - `Start`, over unstarted effective instances (type-major,
    // entity-minor). Fires exactly once per instance. The enabled bit is re-read
    // per dispatch because a transition callback above may have disabled its own
    // instance mid-pass; a skipped instance is *not* marked started, so its
    // `Start` stays owed. One that does run is marked immediately - even if it
    // panicked, and even if it disabled itself - so `Start` never re-fires.
    for tp in &plan {
        if let Some(start) = tp.start_thunk {
            for &entity in &tp.unstarted {
                if !is_enabled_now(scope.world(), entity, tp.cid) {
                    continue;
                }
                if invoke_callback(
                    scope.world(),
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
                states_mut(scope.world()).mark_started(entity, tp.cid);
            }
        }
    }

    // Checkpoint - mark every *still-enabled* effective instance started. This is
    // the managed `START_CHECKPOINT`: it advances `FixedUpdate`/`LateUpdate`-only
    // scripts (which never enter the `Start`/`Update` sub-passes) and ensures a
    // just-started instance is `started` before its first `Update` below. An
    // instance disabled earlier in this pass is left unstarted, so it takes its
    // `Start` when it comes back.
    {
        for tp in &plan {
            for &entity in &tp.active {
                if scope.world().is_instance_enabled_by_id(entity, tp.cid, 0) {
                    states_mut(scope.world()).mark_started(entity, tp.cid);
                }
            }
        }
    }

    // Sub-pass 2 - `Update`, over every effective instance (all now started),
    // re-reading the enabled bit per dispatch for the same reason `Start` does.
    for tp in &plan {
        if let Some(update) = tp.update_thunk {
            for &entity in &tp.active {
                if !is_enabled_now(scope.world(), entity, tp.cid) {
                    continue;
                }
                if invoke_callback(
                    scope.world(),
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

    scope.commit();
    if owns_deferred_scope {
        script_commands::flush_core_commands(world);
    }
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

    let owns_deferred_scope = !script_commands::is_deferred_for(world as *mut World);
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

/// One script type's update-runner plan: the thunks it implements, the instances
/// whose effective gate diverged from their last transition when the pass was
/// planned (`transitions`), its effective instances (`active`), and the subset
/// of those still needing `Start` (`unstarted`). Every list is in ascending
/// entity-index order.
struct UpdateTypePlan<'a> {
    entry: &'a ScriptTypeEntry,
    cid: ComponentTypeId,
    transitions_of: ColumnTransitions<'a>,
    start_thunk: Option<CallbackThunk>,
    update_thunk: Option<CallbackThunk>,
    transitions: Vec<Entity>,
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

/// Build the update-runner plan: every script type this pass has anything to do
/// for (see [`needs_update_pass`]) that has a registered column, sorted by
/// `(execution_order, script type id)`, each with its transitions and effective
/// instances resolved.
///
/// The per-type scan covers the **whole** column, not just the active rows: an
/// instance that just went hierarchy-inactive is exactly the one owed an
/// `OnDisable`, and retaining on activity first would hide it.
#[expect(
    clippy::disallowed_methods,
    reason = "the script lifecycle owns script enable state"
)]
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
            needs_update_pass(e) && e.component_type_id().is_some() && e.resolved_access().is_none()
        })
        .collect();
    types.sort_by_key(|e| (e.execution_order(), e.type_id().0));

    let states = world.get_resource::<NativeScriptStates>();
    types
        .into_iter()
        .map(|entry| {
            let cid = entry.component_type_id().expect("filtered to Some above");
            let mut transitions = Vec::new();
            let mut active = Vec::new();
            let mut unstarted = Vec::new();
            for entity in column_instances(world, cid) {
                let enabled = world.is_instance_enabled_by_id(entity, cid, 0);
                let effective = enabled && world.is_active_in_hierarchy(entity);
                let was = states
                    .as_ref()
                    .is_some_and(|s| s.is_lifecycle_active(entity, cid));
                if effective != was {
                    transitions.push(entity);
                }
                if effective {
                    active.push(entity);
                    if !states.as_ref().is_some_and(|s| s.is_started(entity, cid)) {
                        unstarted.push(entity);
                    }
                }
            }
            UpdateTypePlan {
                entry,
                cid,
                transitions_of: ColumnTransitions::of(entry),
                start_thunk: entry.callback(Callback::Start),
                update_thunk: entry.callback(Callback::Update),
                transitions,
                active,
                unstarted,
            }
        })
        .collect()
}

/// Build a tick-runner plan for `cb`: every script type implementing `cb` with a
/// registered column, sorted by `(execution_order, script type id)`, each with
/// its effective *and started* instances.
#[expect(
    clippy::disallowed_methods,
    reason = "the script lifecycle owns script enable state"
)]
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
                .filter(|&e| states.as_ref().is_some_and(|s| s.is_started(e, cid)))
                .filter(|&e| world.is_instance_enabled_by_id(e, cid, 0))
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

/// Every instance in column `cid`, ascending by entity index - including
/// hierarchy-inactive ones, which may be owed an `OnDisable` transition.
fn column_instances(world: &World, cid: ComponentTypeId) -> Vec<Entity> {
    instances(world, cid, IncludeInactive.into())
}

/// The active-in-hierarchy instances in column `cid`, ascending by entity index.
pub(crate) fn active_instances(world: &World, cid: ComponentTypeId) -> Vec<Entity> {
    instances(world, cid, Active.into())
}

#[expect(
    clippy::disallowed_methods,
    reason = "the script lifecycle owns script enable state"
)]
fn instances(world: &World, cid: ComponentTypeId, policy: ActivityPolicyKind) -> Vec<Entity> {
    let active_only = policy == ActivityPolicyKind::Active;
    let mut entities = Vec::new();
    for table in world.archetypes().tables() {
        if table.has_component(cid) {
            entities.extend(table.rows().map(|(_, entity)| entity).filter(|&entity| {
                !active_only
                    || (world.is_active_in_hierarchy(entity)
                        && world.is_instance_enabled_by_id(entity, cid, 0))
            }));
        }
    }
    entities.sort_by_key(|e| e.index());
    entities
}

/// Whether this instance's per-attachment enabled flag currently reads `true`.
/// Read fresh per dispatch: a callback earlier in the pass may have toggled it.
/// A world with no lifecycle table at all reads as enabled (the absent-entry
/// default - see [`crate::lifecycle`]).
#[expect(
    clippy::disallowed_methods,
    reason = "the script lifecycle owns script enable state"
)]
fn is_enabled_now(world: &World, entity: Entity, cid: ComponentTypeId) -> bool {
    world.is_instance_enabled_by_id(entity, cid, 0)
}

/// Whether the update runner has work for a script type: a per-frame tick
/// callback (whose `started` bookkeeping it advances), an enable/disable
/// callback (whose transitions only it fires), or an application callback -
/// which fires only on *started* instances, so a type carrying nothing else
/// still needs this pass to reach the checkpoint that marks them. A type with
/// none of those is never scanned.
fn needs_update_pass(entry: &ScriptTypeEntry) -> bool {
    entry.callback(Callback::Start).is_some()
        || entry.callback(Callback::Update).is_some()
        || entry.callback(Callback::FixedUpdate).is_some()
        || entry.callback(Callback::LateUpdate).is_some()
        || entry.callback(Callback::OnEnable).is_some()
        || entry.callback(Callback::OnDisable).is_some()
        || entry.callback(Callback::OnApplicationQuit).is_some()
        || entry.callback(Callback::OnApplicationFocusGained).is_some()
        || entry.callback(Callback::OnApplicationFocusLost).is_some()
}

#[cfg(test)]
#[path = "tests/runners/mod.rs"]
mod tests;
