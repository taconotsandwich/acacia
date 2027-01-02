//! End-to-end tests for the per-stage native-script runners, driven against a
//! real `acacia-ecs` `World`.
//!
//! Each test hand-builds a manifest carrying the crate's real production thunks
//! (via the shared [`crate::test_support`] harness), attaches authored scripts
//! through [`attach_pending_native_scripts`], and then drives the runners
//! directly - so `Start`-once, mask-gating, enabled-gating, intra-frame ordering,
//! deferred-command flushing, and panic isolation are all exercised for real.
//!
//! The per-script enabled flag and its `OnEnable`/`OnDisable` transitions live in
//! the included `tests/lifecycle.rs`, which shares the harness below.

#[cfg(not(feature = "std"))]
use crate::test_prelude::*;
use acacia_core::engine::EntityBits;
use alloc::sync::Arc;
use alloc::vec;
use core::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use acacia_app::engine::TimeState;
use acacia_ecs::{Entity, World};
use acacia_scripting_core::ScriptTypeId;

use super::{run_native_fixed_update, run_native_late_update, run_native_update};
use crate::attach::attach_pending_native_scripts;
use crate::callbacks::{Awake, FixedUpdate, LateUpdate, OnDestroy, OnDisable, OnEnable, Start, Update};
use crate::ctx::ScriptCtx;
use crate::lifecycle::NativeScriptStates;
use crate::registry::records::ScriptRecord;
use crate::teardown::install_native_script_teardown_observer;
use crate::test_support::{cid_of, record, registry_of, script, stage, world_with_columns};
use crate::transitions::install_native_script_activity_observer;
use crate::{export::AuthoredFieldError, export::AuthoredScriptFields, export::DeserializeFields};

/// Give a fixture the trivial (no authored `#[field]`s) deserialize impl the
/// record's deserialize thunk requires.
macro_rules! nofields {
    ($ty:ty) => {
        impl DeserializeFields for $ty {
            fn acacia_deserialize_fields(&mut self, _f: &AuthoredScriptFields) -> Result<(), AuthoredFieldError> {
                Ok(())
            }
        }
    };
}

/// Whether `entity`'s instance in column-of-`name` is marked started.
fn is_started(world: &World, registry: &crate::registry::NativeScriptRegistry, name: &str, entity: Entity) -> bool {
    let cid = cid_of(registry, name);
    world
        .get_resource::<NativeScriptStates>()
        .is_some_and(|s| s.is_started(entity, cid))
}

/// Set `entity`'s per-script enabled flag in column-of-`name`, standing in for
/// the host surface (editor inspector, gameplay code) that writes the same table
/// a script's own `cx.set_script_enabled` does.
fn set_script_enabled(
    world: &mut World,
    registry: &crate::registry::NativeScriptRegistry,
    name: &str,
    entity: Entity,
    enabled: bool,
) {
    let cid = cid_of(registry, name);
    world.set_instance_enabled_by_id(entity, cid, 0, enabled);
}

// ---- Fixture: Start + Update, records its own callback trace ---------------

/// Logs each callback into its own fields, so a test can read the trace back
/// from the live instance. `accum` sums `cx.delta_time()` to prove timing flows.
#[derive(Default, Clone)]
struct Mover {
    starts: u32,
    updates: u32,
    accum: f32,
    trace: Vec<u8>,
}
nofields!(Mover);

const EV_START: u8 = 0;
const EV_UPDATE: u8 = 1;

impl Start for Mover {
    fn start(&mut self, _cx: &mut ScriptCtx) {
        self.starts += 1;
        self.trace.push(EV_START);
    }
}

impl Update for Mover {
    fn update(&mut self, cx: &mut ScriptCtx) {
        self.updates += 1;
        self.accum += cx.delta_time();
        self.trace.push(EV_UPDATE);
    }
}

#[test]
fn start_fires_once_before_first_update_and_mid_run_attach_starts_next_cycle() {
    let records = [record!(Mover, "test_game::Mover")];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    let cid = cid_of(&registry, "test_game::Mover");
    let mut time = acacia_app::engine::TimeState::new().into_time();
    TimeState::of_mut(&mut time).set_delta_secs(0.5);
    world.insert_resource(time);

    let a = world.spawn();
    stage(&mut world, a, &[("test_game::Mover", b"", true)]);
    assert_eq!(attach_pending_native_scripts(&mut world, &registry).attached, 1);

    // Frame 1: Start then Update, in that order, same frame.
    let r1 = run_native_update(&mut world, &registry);
    assert_eq!((r1.columns_scanned, r1.started, r1.invoked), (1, 1, 1));
    // SAFETY: `cid` is Mover's column and `a` carries it.
    assert_eq!({ script::<Mover>(&world, a, cid) }.trace, vec![EV_START, EV_UPDATE]);

    // A script attached mid-run gets its Start on the *next* cycle, not retroactively.
    let b = world.spawn();
    stage(&mut world, b, &[("test_game::Mover", b"", true)]);
    assert_eq!(attach_pending_native_scripts(&mut world, &registry).attached, 1);

    // Frame 2: `a` already started (no second Start), `b` starts now.
    let r2 = run_native_update(&mut world, &registry);
    assert_eq!((r2.started, r2.invoked), (1, 2), "only b starts; both update");

    // SAFETY: both entities carry Mover's column `cid`.
    let a_state = { script::<Mover>(&world, a, cid) };
    let b_state = { script::<Mover>(&world, b, cid) };
    assert_eq!(a_state.starts, 1, "Start fires exactly once");
    assert_eq!(a_state.updates, 2);
    assert_eq!(a_state.accum, 1.0, "delta_time flowed through both updates");
    assert_eq!(b_state.trace, vec![EV_START, EV_UPDATE], "b started this cycle");
}

// ---- Fixture: a pure-data holder (no callbacks) ----------------------------

#[derive(Default, Clone)]
struct PureData {
    _v: u32,
}
nofields!(PureData);

#[test]
fn mask_gating_never_scans_columns_without_the_stage_callback() {
    // `Mover` has Start+Update (a tick type); `PureData` has none.
    let records = [
        record!(Mover, "test_game::Mover"),
        record!(PureData, "test_game::PureData"),
    ];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);

    let m = world.spawn();
    stage(&mut world, m, &[("test_game::Mover", b"", true)]);
    let d = world.spawn();
    stage(&mut world, d, &[("test_game::PureData", b"", true)]);
    assert_eq!(attach_pending_native_scripts(&mut world, &registry).attached, 2);

    // The update runner scans only tick types: PureData's column is never queried.
    let upd = run_native_update(&mut world, &registry);
    assert_eq!(upd.columns_scanned, 1, "only the tick type is scanned");

    // Mover implements neither FixedUpdate nor LateUpdate, so those runners scan
    // zero columns - the cheap proof that a missing stage callback skips whole
    // columns, not just individual instances.
    assert_eq!(run_native_fixed_update(&mut world, &registry).columns_scanned, 0);
    assert_eq!(run_native_late_update(&mut world, &registry).columns_scanned, 0);
}

#[test]
fn enabled_gating_skips_inactive_nodes_until_reactivated() {
    let records = [record!(Mover, "test_game::Mover")];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    let cid = cid_of(&registry, "test_game::Mover");

    let active = world.spawn();
    stage(&mut world, active, &[("test_game::Mover", b"", true)]);
    let inactive = world.spawn();
    stage(&mut world, inactive, &[("test_game::Mover", b"", true)]);
    assert_eq!(attach_pending_native_scripts(&mut world, &registry).attached, 2);
    world.set_active(inactive, false);

    // Frame 1: only the active node runs; the inactive one is untouched and is
    // not even marked started.
    let r1 = run_native_update(&mut world, &registry);
    assert_eq!((r1.started, r1.invoked), (1, 1));
    // SAFETY: both entities carry Mover's column `cid`.
    assert_eq!({ script::<Mover>(&world, inactive, cid) }.updates, 0);
    assert!(!is_started(&world, &registry, "test_game::Mover", inactive));

    // Reactivate: it now starts and updates for the first time.
    world.set_active(inactive, true);
    let r2 = run_native_update(&mut world, &registry);
    assert_eq!(r2.started, 1, "the now-active node starts this cycle");
    // SAFETY: `inactive` carries Mover's column `cid`.
    assert_eq!(
        { script::<Mover>(&world, inactive, cid) }.trace,
        vec![EV_START, EV_UPDATE]
    );
}

// ---- Fixture: a full-lifecycle tick script for intra-frame ordering --------

#[derive(Default, Clone)]
struct Ticks {
    fixed: u32,
    updates: u32,
    late: u32,
}
nofields!(Ticks);

impl Start for Ticks {
    fn start(&mut self, _cx: &mut ScriptCtx) {}
}
impl Update for Ticks {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.updates += 1;
    }
}
impl FixedUpdate for Ticks {
    fn fixed_update(&mut self, _cx: &mut ScriptCtx) {
        self.fixed += 1;
    }
}
impl LateUpdate for Ticks {
    fn late_update(&mut self, _cx: &mut ScriptCtx) {
        self.late += 1;
    }
}

#[test]
fn first_fixed_update_lands_next_frame_first_late_update_same_frame() {
    let records = [record!(Ticks, "test_game::Ticks")];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    let cid = cid_of(&registry, "test_game::Ticks");

    let e = world.spawn();
    stage(&mut world, e, &[("test_game::Ticks", b"", true)]);
    assert_eq!(attach_pending_native_scripts(&mut world, &registry).attached, 1);

    // One frame is Fixed (before Update) -> Update (marks started) -> Late (after
    // Update), mirroring the phase order in `crate::schedule`.
    let frame = |world: &mut World, registry: &_| {
        run_native_fixed_update(world, registry);
        run_native_update(world, registry);
        run_native_late_update(world, registry);
    };

    frame(&mut world, &registry);
    // SAFETY: `e` carries Ticks' column `cid`.
    let after1 = { script::<Ticks>(&world, e, cid) };
    assert_eq!(after1.fixed, 0, "FixedUpdate runs before Update marks started");
    assert_eq!(after1.updates, 1);
    assert_eq!(after1.late, 1, "LateUpdate runs after Update, so same frame");
    drop(after1);

    frame(&mut world, &registry);
    // SAFETY: `e` carries Ticks' column `cid`.
    let after2 = { script::<Ticks>(&world, e, cid) };
    assert_eq!(after2.fixed, 1, "first FixedUpdate lands the frame after Start");
    assert_eq!((after2.updates, after2.late), (2, 2));
}

// ---- Fixtures: deterministic cross-type / cross-entity ordering ------------

static ORDER_LOG: Mutex<Vec<(u8, u32)>> = Mutex::new(Vec::new());

#[derive(Default, Clone)]
struct OrderA;
nofields!(OrderA);
impl Update for OrderA {
    fn update(&mut self, cx: &mut ScriptCtx) {
        ORDER_LOG.lock().unwrap().push((b'a', cx.entity().index()));
    }
}

#[derive(Default, Clone)]
struct OrderB;
nofields!(OrderB);
impl Update for OrderB {
    fn update(&mut self, cx: &mut ScriptCtx) {
        ORDER_LOG.lock().unwrap().push((b'b', cx.entity().index()));
    }
}

#[test]
fn update_order_is_deterministic_type_major_and_ascending_by_entity() {
    ORDER_LOG.lock().unwrap().clear();

    let records = [
        record!(OrderA, "test_game::OrderA"),
        record!(OrderB, "test_game::OrderB"),
    ];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);

    // Interleave spawns so entity index order != attach-name order.
    let a0 = world.spawn();
    stage(&mut world, a0, &[("test_game::OrderA", b"", true)]);
    let b0 = world.spawn();
    stage(&mut world, b0, &[("test_game::OrderB", b"", true)]);
    let a1 = world.spawn();
    stage(&mut world, a1, &[("test_game::OrderA", b"", true)]);
    let b1 = world.spawn();
    stage(&mut world, b1, &[("test_game::OrderB", b"", true)]);
    assert_eq!(attach_pending_native_scripts(&mut world, &registry).attached, 4);

    run_native_update(&mut world, &registry);
    let pass1 = core::mem::take(&mut *ORDER_LOG.lock().unwrap());
    run_native_update(&mut world, &registry);
    let pass2 = core::mem::take(&mut *ORDER_LOG.lock().unwrap());

    assert_eq!(pass1, pass2, "iteration order is deterministic across passes");
    assert_eq!(pass1.len(), 4);

    // Type-major: all of one type's entities are contiguous (no interleaving),
    // and within each type entities run ascending by index.
    let mut groups: Vec<(u8, Vec<u32>)> = Vec::new();
    for (tag, idx) in pass1 {
        match groups.last_mut() {
            Some((t, idxs)) if *t == tag => idxs.push(idx),
            _ => groups.push((tag, vec![idx])),
        }
    }
    assert_eq!(groups.len(), 2, "each type forms one contiguous run (type-major)");
    for (_, idxs) in &groups {
        let mut sorted = idxs.clone();
        sorted.sort_unstable();
        assert_eq!(*idxs, sorted, "entities within a type run ascending by index");
    }
}

// ---- Fixtures: authored execution_order beats the type-id tiebreak ----------

static EXEC_LOG: Mutex<Vec<u8>> = Mutex::new(Vec::new());

#[derive(Default, Clone)]
struct ExecOne;
nofields!(ExecOne);
impl Update for ExecOne {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        EXEC_LOG.lock().unwrap().push(b'1');
    }
}

#[derive(Default, Clone)]
struct ExecTwo;
nofields!(ExecTwo);
impl Update for ExecTwo {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        EXEC_LOG.lock().unwrap().push(b'2');
    }
}

#[test]
fn execution_order_beats_the_type_id_tiebreak() {
    EXEC_LOG.lock().unwrap().clear();

    // Give the type with the *larger* type id the lower execution_order: the
    // id tiebreak alone would run it second, so it running first proves the
    // sort consults the authored order before the id.
    let one_id = ScriptTypeId::from_name("test_game::ExecOne");
    let two_id = ScriptTypeId::from_name("test_game::ExecTwo");
    let (one_order, two_order, expect_first) = if one_id.value() > two_id.value() {
        (-1, 0, b'1')
    } else {
        (0, -1, b'2')
    };
    let records = [
        ScriptRecord {
            execution_order: one_order,
            ..record!(ExecOne, "test_game::ExecOne")
        },
        ScriptRecord {
            execution_order: two_order,
            ..record!(ExecTwo, "test_game::ExecTwo")
        },
    ];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);

    let one = world.spawn();
    stage(&mut world, one, &[("test_game::ExecOne", b"", true)]);
    let two = world.spawn();
    stage(&mut world, two, &[("test_game::ExecTwo", b"", true)]);
    assert_eq!(attach_pending_native_scripts(&mut world, &registry).attached, 2);

    run_native_update(&mut world, &registry);
    let log = core::mem::take(&mut *EXEC_LOG.lock().unwrap());
    assert_eq!(log.len(), 2);
    assert_eq!(
        log[0], expect_first,
        "the lower execution_order runs first regardless of type-id order"
    );
}

// ---- Fixtures: deferred structural command flushed after the pass ----------

static VICTIM: Mutex<Option<Entity>> = Mutex::new(None);
static VICTIM_UPDATES: AtomicU32 = AtomicU32::new(0);

#[derive(Default, Clone)]
struct Killer;
nofields!(Killer);
impl Update for Killer {
    fn update(&mut self, cx: &mut ScriptCtx) {
        if let Some(v) = *VICTIM.lock().unwrap() {
            cx.destroy(v);
        }
    }
}

#[derive(Default, Clone)]
struct Victim;
nofields!(Victim);
impl Update for Victim {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        VICTIM_UPDATES.fetch_add(1, Ordering::SeqCst);
    }
}

#[test]
fn structural_commands_are_deferred_during_the_pass_and_flushed_after() {
    VICTIM_UPDATES.store(0, Ordering::SeqCst);

    let records = [
        record!(Killer, "test_game::Killer"),
        record!(Victim, "test_game::Victim"),
    ];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);

    let killer = world.spawn();
    stage(&mut world, killer, &[("test_game::Killer", b"", true)]);
    let victim = world.spawn();
    stage(&mut world, victim, &[("test_game::Victim", b"", true)]);
    assert_eq!(attach_pending_native_scripts(&mut world, &registry).attached, 2);
    *VICTIM.lock().unwrap() = Some(victim);

    run_native_update(&mut world, &registry);

    // The victim's own Update still ran this pass (its despawn was deferred),
    // and the despawn was applied by the flush once the pass closed.
    assert_eq!(
        VICTIM_UPDATES.load(Ordering::SeqCst),
        1,
        "deferred: victim updated before removal"
    );
    assert!(!world.is_alive(victim), "flush after the pass applied the destroy");
    *VICTIM.lock().unwrap() = None;
}

// ---- Fixtures: a panicking script does not poison the pass ------------------

#[cfg(feature = "std")]
#[derive(Default, Clone)]
struct Panicker;
#[cfg(feature = "std")]
nofields!(Panicker);
#[cfg(feature = "std")]
impl Update for Panicker {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        panic!("boom from a script Update");
    }
}

#[cfg(feature = "std")]
#[derive(Default, Clone)]
struct Survivor {
    updates: u32,
}
#[cfg(feature = "std")]
nofields!(Survivor);
#[cfg(feature = "std")]
impl Update for Survivor {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.updates += 1;
    }
}

#[cfg(feature = "std")]
#[test]
fn a_panicking_script_is_caught_and_does_not_poison_the_pass() {
    let records = [
        record!(Panicker, "test_game::Panicker"),
        record!(Survivor, "test_game::Survivor"),
    ];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    let survivor_cid = cid_of(&registry, "test_game::Survivor");

    let bad = world.spawn();
    stage(&mut world, bad, &[("test_game::Panicker", b"", true)]);
    let good = world.spawn();
    stage(&mut world, good, &[("test_game::Survivor", b"", true)]);
    assert_eq!(attach_pending_native_scripts(&mut world, &registry).attached, 2);

    let report = run_native_update(&mut world, &registry);
    assert_eq!(report.panicked, 1, "the panic was caught");
    assert_eq!(report.invoked, 1, "the other script still ran");

    // SAFETY: `good` carries Survivor's column.
    assert_eq!({ script::<Survivor>(&world, good, survivor_cid) }.updates, 1);
    assert!(world.is_alive(bad), "the panicking entity is untouched, not despawned");
}

#[cfg(feature = "std")]
#[derive(Default, Clone)]
struct StartPanicker {
    updates: u32,
}
#[cfg(feature = "std")]
nofields!(StartPanicker);
#[cfg(feature = "std")]
impl Start for StartPanicker {
    fn start(&mut self, _cx: &mut ScriptCtx) {
        panic!("boom from a script Start");
    }
}
#[cfg(feature = "std")]
impl Update for StartPanicker {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.updates += 1;
    }
}

#[cfg(feature = "std")]
#[test]
fn a_panicking_start_is_caught_counted_and_marked_started() {
    let records = [
        record!(StartPanicker, "test_game::StartPanicker"),
        record!(Mover, "test_game::Mover"),
    ];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    let panicker_cid = cid_of(&registry, "test_game::StartPanicker");
    let mover_cid = cid_of(&registry, "test_game::Mover");

    let bad = world.spawn();
    stage(&mut world, bad, &[("test_game::StartPanicker", b"", true)]);
    let good = world.spawn();
    stage(&mut world, good, &[("test_game::Mover", b"", true)]);
    assert_eq!(attach_pending_native_scripts(&mut world, &registry).attached, 2);

    let r1 = run_native_update(&mut world, &registry);
    assert_eq!(r1.panicked, 1, "the Start panic was caught and counted");
    assert_eq!(r1.started, 1, "the healthy script still started");
    assert_eq!(r1.invoked, 2, "Update still ran on both scripts");
    assert!(is_started(&world, &registry, "test_game::StartPanicker", bad));

    let r2 = run_native_update(&mut world, &registry);
    assert_eq!((r2.started, r2.panicked, r2.invoked), (0, 0, 2));
    // SAFETY: both entities carry their registered script columns.
    assert_eq!({ script::<StartPanicker>(&world, bad, panicker_cid) }.updates, 2);
    assert_eq!({ script::<Mover>(&world, good, mover_cid) }.starts, 1);
}

#[derive(Default, Clone)]
struct FocusLostOnly {
    lost: u32,
}
nofields!(FocusLostOnly);

impl crate::callbacks::OnApplicationFocusLost for FocusLostOnly {
    fn on_application_focus_lost(&mut self, _cx: &mut ScriptCtx) {
        self.lost += 1;
    }
}

#[test]
fn focus_lost_only_exclusive_script_enters_update_pass_and_marks_started() {
    let records = [record!(FocusLostOnly, "test_game::FocusLostOnly")];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    let cid = cid_of(&registry, "test_game::FocusLostOnly");

    let entity = world.spawn();
    stage(&mut world, entity, &[("test_game::FocusLostOnly", b"", true)]);
    assert_eq!(attach_pending_native_scripts(&mut world, &registry).attached, 1);

    let upd = run_native_update(&mut world, &registry);
    assert_eq!(upd.columns_scanned, 1);
    assert!(is_started(&world, &registry, "test_game::FocusLostOnly", entity));

    let sig = crate::application::run_native_application_signal(
        &mut world,
        &registry,
        crate::mask::Callback::OnApplicationFocusLost,
    );
    assert_eq!(sig.invoked, 1);
    // SAFETY: `cid` is FocusLostOnly's column and `entity` carries it.
    assert_eq!({ script::<FocusLostOnly>(&world, entity, cid) }.lost, 1);
}

// The enabled-flag suite, split out for file size only: it shares this file's
// fixtures and helpers, so it is included rather than made a submodule.
include!("lifecycle.rs");

// The node-activity suite, included for the same reason.
include!("activity.rs");
