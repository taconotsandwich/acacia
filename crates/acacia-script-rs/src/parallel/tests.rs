//! End-to-end tests for the declared-access parallel runner, driven through a
//! real `acacia-ecs` [`Schedule`] over a real `World` - the exact dispatch path
//! production uses (`run_once` -> phase executor -> rayon workers).
//!
//! Concurrency claims are *proved*, not classified, where the test says so: the
//! overlap test uses a two-party rendezvous barrier inside the callbacks (both
//! scripts observe each other mid-callback, impossible under serialization),
//! guarded on the global rayon pool actually having two workers. Serialization
//! of conflicting types is proved behaviourally (an overlap-detecting critical
//! section plus a lost-update check) *and* via `Access::conflicts_with`, the
//! predicate the executor's dependency graph is built from.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use acacia_ecs::{Component, Entity, Parent, Schedule, World};
use acacia_scripting_core::time::TimeResource;
use acacia_scripting_core::ScriptTypeId;

use super::install_declared_script_nodes;
use crate::__private::{access_list, access_name, EMPTY_ACCESS};
use crate::abi::{AccessList, AccessName, ScriptRecord};
use crate::access::{resolve_script_access, ResourceAccessRegistry};
use crate::attach::attach_pending_native_scripts;
use crate::callbacks::{FixedUpdate, LateUpdate, Start, Update};
use crate::ctx::ScriptCtx;
use crate::registry::NativeScriptRegistry;
use crate::runners::run_native_update;
use crate::schedule::{native_script_update_key, NATIVE_SCRIPT_UPDATE_PHASE};
use crate::test_support::{cid_of, registry_of, script, stage, world_with_columns};

// ---- Harness ----------------------------------------------------------------

/// Build a [`ScriptRecord`] with real autoref-resolved callback slots *and*
/// declared-access lists (the `record!` harness macro hard-codes empty access).
/// The four axis arguments are [`AccessList`] values (see the statics below).
macro_rules! record_decl {
    ($ty:ty, $name:expr, $cr:expr, $cw:expr, $rr:expr, $rw:expr) => {{
        use crate::__private::*;
        let slots: [crate::abi::OptCallbackThunk; 8] = [
            (&Probe::<$ty>(::core::marker::PhantomData)).awake_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_enable_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).start_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).update_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).fixed_update_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).late_update_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_disable_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_destroy_slot(),
        ];
        make_record::<$ty>(
            $name,
            deserialize_thunk::<$ty>,
            slots,
            [$cr, $cw, $rr, $rw],
            EMPTY_FIELDS,
            &[],
        )
    }};
}

// Engine-like components the scripts declare access to, registered by name.
struct Position {
    x: f32,
}
impl Component for Position {
    fn name() -> &'static str {
        "Position"
    }
}
struct Velocity {
    v: f32,
}
impl Component for Velocity {
    fn name() -> &'static str {
        "Velocity"
    }
}
struct Health {
    value: i32,
}
impl Component for Health {
    fn name() -> &'static str {
        "Health"
    }
}

// Declared-access name lists and their `AccessList` views ('static, as the
// derive would emit them). `RP` = read Position (the "make it declared, conflict
// with nothing" declaration most fixtures use), `E` = empty axis.
static READ_POS: [AccessName; 1] = [access_name("Position")];
static READ_VEL: [AccessName; 1] = [access_name("Velocity")];
static WRITE_POS: [AccessName; 1] = [access_name("Position")];
static WRITE_HP: [AccessName; 1] = [access_name("Health")];
static READ_TIME: [AccessName; 1] = [access_name("TimeResource")];
static RP: AccessList = access_list(&READ_POS);
static RV: AccessList = access_list(&READ_VEL);
static WP: AccessList = access_list(&WRITE_POS);
static WH: AccessList = access_list(&WRITE_HP);
static RT: AccessList = access_list(&READ_TIME);
const E: AccessList = EMPTY_ACCESS;

/// Registry + world with the named engine components, `TimeResource`
/// (delta 0.5s), and every declared access resolved - ready to install nodes.
fn setup(records: &[ScriptRecord]) -> (NativeScriptRegistry, World) {
    let mut registry = registry_of(records);
    let mut world = world_with_columns(&mut registry);
    world.register_component::<Position>("Position");
    world.register_component::<Velocity>("Velocity");
    world.register_component::<Health>("Health");
    // Hierarchy columns, so a flushed SetParent command can wire an edge.
    world.register_component::<Parent>("Parent");
    world.register_component::<acacia_ecs::Children>("Children");
    world.insert_resource(TimeResource {
        delta_time: 0.5,
        ..Default::default()
    });
    let mut resources = ResourceAccessRegistry::new();
    resources.register::<TimeResource>("TimeResource");
    resolve_script_access(&world, &mut registry, &resources).expect("declared access resolves");
    (registry, world)
}

/// Spawn an entity staged with one authored script (attach it via
/// [`attach_pending_native_scripts`] afterwards).
fn spawn_scripted(world: &mut World, name: &str) -> Entity {
    let entity = world.spawn();
    stage(world, entity, &[(name, b"", true)]);
    entity
}

fn attach_all(world: &mut World, registry: &NativeScriptRegistry, expected: usize) {
    assert_eq!(
        attach_pending_native_scripts(world, registry).attached,
        expected
    );
}

fn busy_wait(duration: Duration) {
    let end = Instant::now() + duration;
    while Instant::now() < end {
        std::hint::spin_loop();
    }
}

// ---- Declared reads/writes through cx, driven by the real schedule ----------

/// Reads its node's `Velocity` and `TimeResource` (declared reads) and
/// integrates into `Position` (declared write), all through the declared cx.
#[derive(Default, Clone)]
struct Mover;
impl Update for Mover {
    fn update(&mut self, cx: &mut ScriptCtx) {
        assert!(cx.has::<Velocity>(), "declared read: has() must see it");
        let vel = cx.get::<Velocity>().map(|v| v.v).unwrap_or(0.0);
        let dt = cx
            .resource::<TimeResource>()
            .map(|t| t.delta_time)
            .unwrap_or(0.0);
        assert_eq!(dt, cx.delta_time(), "ctx timing mirrors TimeResource");
        if let Some(pos) = cx.get_mut::<Position>() {
            pos.x += vel * dt;
        }
    }
}

#[test]
fn declared_script_reads_and_writes_components_through_cx() {
    let records = [record_decl!(Mover, "pt::Mover", RV, WP, RT, E)];
    let (registry, mut world) = setup(&records);

    let e = spawn_scripted(&mut world, "pt::Mover");
    world.add_component(e, Position { x: 0.0 });
    world.add_component(e, Velocity { v: 2.0 });
    attach_all(&mut world, &registry, 1);

    let mut schedule = Schedule::new();
    assert_eq!(install_declared_script_nodes(&mut schedule, &registry), 1);

    schedule.run_once(&mut world);
    schedule.run_once(&mut world);

    // Two frames at v=2.0, dt=0.5 -> x advanced by 2.0 exactly.
    let pos = world.get_component::<Position>(e).expect("Position lives");
    assert_eq!(pos.x, 2.0, "declared read(Velocity)/write(Position) flowed");
}

// ---- Two disjoint declared types really overlap (rendezvous-proved) ---------

static RV_ARRIVED: AtomicU32 = AtomicU32::new(0);
static RV_TIMED_OUT: AtomicBool = AtomicBool::new(false);

/// Two-party barrier: each participant announces itself, then waits to observe
/// the other *inside its own callback window*. Under serialization the first
/// party can never see the second and times out - so completing without a
/// timeout proves the two callbacks were live simultaneously (real overlap).
fn rendezvous() {
    RV_ARRIVED.fetch_add(1, Ordering::SeqCst);
    let deadline = Instant::now() + Duration::from_secs(5);
    while RV_ARRIVED.load(Ordering::SeqCst) < 2 {
        if Instant::now() > deadline {
            RV_TIMED_OUT.store(true, Ordering::SeqCst);
            return;
        }
        std::hint::spin_loop();
    }
}

#[derive(Default, Clone)]
struct RvA {
    ran: bool,
}
impl Update for RvA {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        rendezvous();
        self.ran = true;
    }
}
#[derive(Default, Clone)]
struct RvB {
    ran: bool,
}
impl Update for RvB {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        rendezvous();
        self.ran = true;
    }
}

#[test]
fn two_disjoint_declared_types_run_concurrently_on_workers() {
    let records = [
        record_decl!(RvA, "pt::RvA", RP, E, E, E),
        record_decl!(RvB, "pt::RvB", RP, E, E, E),
    ];
    let (registry, mut world) = setup(&records);

    // The scheduler's own predicate agrees the two cannot conflict (read/read
    // plus distinct self columns) - the *classified* half of the claim.
    let a = registry.get(ScriptTypeId::from_name("pt::RvA")).unwrap();
    let b = registry.get(ScriptTypeId::from_name("pt::RvB")).unwrap();
    assert!(!a
        .resolved_access()
        .unwrap()
        .conflicts_with(b.resolved_access().unwrap()));

    let ea = spawn_scripted(&mut world, "pt::RvA");
    let eb = spawn_scripted(&mut world, "pt::RvB");
    attach_all(&mut world, &registry, 2);

    let mut schedule = Schedule::new();
    assert_eq!(install_declared_script_nodes(&mut schedule, &registry), 2);
    schedule.run_once(&mut world);

    // SAFETY: each cid is the fixture's own column and its entity carries it.
    assert!(unsafe { script::<RvA>(&world, ea, cid_of(&registry, "pt::RvA")) }.ran);
    assert!(unsafe { script::<RvB>(&world, eb, cid_of(&registry, "pt::RvB")) }.ran);

    // The *proved* half: with two rayon workers available, both callbacks must
    // have observed each other mid-flight. (On a one-worker pool overlap is
    // impossible by construction; the honest move is to skip, not fake, it.)
    if rayon::current_num_threads() >= 2 {
        assert!(
            !RV_TIMED_OUT.load(Ordering::SeqCst),
            "disjoint declared nodes did not overlap on a multi-worker pool"
        );
    } else {
        eprintln!("skipping overlap assertion: rayon pool has a single worker");
    }
}

// ---- Two conflicting declared types serialize --------------------------------

static CRIT_IN: AtomicBool = AtomicBool::new(false);
static CRIT_OVERLAP: AtomicBool = AtomicBool::new(false);
static CRIT_TARGET: Mutex<Option<Entity>> = Mutex::new(None);

/// A deliberately racy read-modify-write on the shared `Health` target: if two
/// instances ever overlap, the overlap flag trips and/or an update is lost.
fn bump_shared_health(cx: &mut ScriptCtx) {
    if CRIT_IN.swap(true, Ordering::SeqCst) {
        CRIT_OVERLAP.store(true, Ordering::SeqCst);
    }
    let target = CRIT_TARGET.lock().unwrap().expect("target set");
    let hp = cx.get_on_mut::<Health>(target).expect("target has Health");
    let read = hp.value;
    busy_wait(Duration::from_millis(2));
    hp.value = read + 1;
    CRIT_IN.store(false, Ordering::SeqCst);
}

#[derive(Default, Clone)]
struct WrA;
impl Update for WrA {
    fn update(&mut self, cx: &mut ScriptCtx) {
        bump_shared_health(cx);
    }
}
#[derive(Default, Clone)]
struct WrB;
impl Update for WrB {
    fn update(&mut self, cx: &mut ScriptCtx) {
        bump_shared_health(cx);
    }
}

#[test]
fn conflicting_declared_types_serialize() {
    let records = [
        record_decl!(WrA, "pt::WrA", E, WH, E, E),
        record_decl!(WrB, "pt::WrB", E, WH, E, E),
    ];
    let (registry, mut world) = setup(&records);

    // The graph is built from exactly this predicate: write/write conflicts.
    let a = registry.get(ScriptTypeId::from_name("pt::WrA")).unwrap();
    let b = registry.get(ScriptTypeId::from_name("pt::WrB")).unwrap();
    assert!(a
        .resolved_access()
        .unwrap()
        .conflicts_with(b.resolved_access().unwrap()));

    spawn_scripted(&mut world, "pt::WrA");
    spawn_scripted(&mut world, "pt::WrB");
    let target = world.spawn();
    world.add_component(target, Health { value: 0 });
    *CRIT_TARGET.lock().unwrap() = Some(target);
    attach_all(&mut world, &registry, 2);

    let mut schedule = Schedule::new();
    install_declared_script_nodes(&mut schedule, &registry);
    for _ in 0..3 {
        schedule.run_once(&mut world);
    }

    assert!(
        !CRIT_OVERLAP.load(Ordering::SeqCst),
        "conflicting declared nodes overlapped"
    );
    // No lost update across 3 frames x 2 writers of the racy RMW.
    assert_eq!(world.get_component::<Health>(target).unwrap().value, 6);
    *CRIT_TARGET.lock().unwrap() = None;
}

// ---- Declared + exclusive mix: ordered, deterministic, no double-run --------

static MIX_LOG: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

#[derive(Default, Clone)]
struct DeclLog;
impl Update for DeclLog {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        MIX_LOG.lock().unwrap().push("declared");
    }
}
#[derive(Default, Clone)]
struct ExclLog;
impl Update for ExclLog {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        MIX_LOG.lock().unwrap().push("exclusive");
    }
}

#[test]
fn declared_and_exclusive_scripts_mix_deterministically() {
    MIX_LOG.lock().unwrap().clear();
    let records = [
        record_decl!(DeclLog, "pt::DeclLog", RP, E, E, E),
        // No declarations: stays exclusive, driven by the stage runner.
        record_decl!(ExclLog, "pt::ExclLog", E, E, E, E),
    ];
    let (registry, mut world) = setup(&records);
    spawn_scripted(&mut world, "pt::DeclLog");
    spawn_scripted(&mut world, "pt::ExclLog");
    attach_all(&mut world, &registry, 2);

    // Production wiring shape: declared parallel nodes + the world-exclusive
    // update runner (which skips declared types) in the same phase.
    let mut schedule = Schedule::new();
    assert_eq!(install_declared_script_nodes(&mut schedule, &registry), 1);
    let handle = Arc::new(registry);
    let runner = handle.clone();
    schedule.upsert_exclusive_system(
        NATIVE_SCRIPT_UPDATE_PHASE,
        native_script_update_key(),
        "acacia_native_scripts_update",
        move |world| {
            run_native_update(world, &runner);
        },
    );

    schedule.run_once(&mut world);
    schedule.run_once(&mut world);

    // Per frame: the declared node first (Declared sorts before WorldExclusive
    // and the exclusive runner is a full barrier), then the exclusive runner -
    // and each script ran exactly once per frame (no double-run of the declared
    // type by the exclusive runner).
    assert_eq!(
        *MIX_LOG.lock().unwrap(),
        vec!["declared", "exclusive", "declared", "exclusive"]
    );
}

// ---- Undeclared access: crude, caught, sound ---------------------------------

static VIOLATION_PRE: AtomicU32 = AtomicU32::new(0);
static VIOLATION_POST: AtomicU32 = AtomicU32::new(0);

/// Declares only read(Position) but tries to *write* Velocity: the declared cx
/// must panic (crude), the runner must catch it (sound), and the rest of the
/// pass must proceed.
#[derive(Default, Clone)]
struct Violator;
impl Update for Violator {
    fn update(&mut self, cx: &mut ScriptCtx) {
        VIOLATION_PRE.fetch_add(1, Ordering::SeqCst);
        let own = cx.entity();
        let _ = cx.get_on_mut::<Velocity>(own); // undeclared write -> panics
        VIOLATION_POST.fetch_add(1, Ordering::SeqCst);
    }
}

#[derive(Default, Clone)]
struct Bystander {
    updates: u32,
}
impl Update for Bystander {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.updates += 1;
    }
}

#[test]
fn undeclared_access_panics_crudely_and_is_isolated() {
    let records = [
        record_decl!(Violator, "pt::Violator", RP, E, E, E),
        record_decl!(Bystander, "pt::Bystander", RP, E, E, E),
    ];
    let (registry, mut world) = setup(&records);
    let bad = spawn_scripted(&mut world, "pt::Violator");
    let good = spawn_scripted(&mut world, "pt::Bystander");
    attach_all(&mut world, &registry, 2);

    let mut schedule = Schedule::new();
    install_declared_script_nodes(&mut schedule, &registry);
    schedule.run_once(&mut world);
    schedule.run_once(&mut world);

    // The violation fired every frame, never completed, and poisoned nothing.
    assert_eq!(VIOLATION_PRE.load(Ordering::SeqCst), 2);
    assert_eq!(VIOLATION_POST.load(Ordering::SeqCst), 0);
    assert!(world.is_alive(bad), "violator entity untouched");
    // SAFETY: `good` carries Bystander's column.
    assert_eq!(
        unsafe { script::<Bystander>(&world, good, cid_of(&registry, "pt::Bystander")) }.updates,
        2,
        "the sibling declared script kept running"
    );
}

// ---- A plain script panic on a worker is isolated ----------------------------

#[derive(Default, Clone)]
struct WorkerPanicker;
impl Update for WorkerPanicker {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        panic!("boom from a declared script on a worker");
    }
}

#[test]
fn a_panicking_declared_script_does_not_poison_the_frame() {
    let records = [
        record_decl!(WorkerPanicker, "pt::WorkerPanicker", RP, E, E, E),
        record_decl!(Bystander, "pt::Bystander2", RP, E, E, E),
    ];
    let (registry, mut world) = setup(&records);
    let bad = spawn_scripted(&mut world, "pt::WorkerPanicker");
    let good = spawn_scripted(&mut world, "pt::Bystander2");
    attach_all(&mut world, &registry, 2);

    let mut schedule = Schedule::new();
    install_declared_script_nodes(&mut schedule, &registry);
    // Both frames complete: the per-callback catch on the worker eats the panic
    // before it can reach the executor's node-level unwind path.
    schedule.run_once(&mut world);
    schedule.run_once(&mut world);

    assert!(world.is_alive(bad));
    // SAFETY: `good` carries Bystander's column.
    assert_eq!(
        unsafe { script::<Bystander>(&world, good, cid_of(&registry, "pt::Bystander2")) }.updates,
        2
    );
}

// ---- Deferred commands from concurrent nodes apply deterministically --------

static DEF_VICTIM: Mutex<Option<Entity>> = Mutex::new(None);
static DEF_TARGET_A: Mutex<Option<Entity>> = Mutex::new(None);
static DEF_TARGET_B: Mutex<Option<Entity>> = Mutex::new(None);

#[derive(Default, Clone)]
struct DeferA;
impl Update for DeferA {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let victim = DEF_VICTIM.lock().unwrap().expect("victim set");
        let parent = DEF_TARGET_A.lock().unwrap().expect("target set");
        cx.set_parent(victim, parent);
    }
}
#[derive(Default, Clone)]
struct DeferB;
impl Update for DeferB {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let victim = DEF_VICTIM.lock().unwrap().expect("victim set");
        let parent = DEF_TARGET_B.lock().unwrap().expect("target set");
        cx.set_parent(victim, parent);
    }
}

#[test]
fn deferred_commands_from_concurrent_scripts_apply_in_type_id_order() {
    let records = [
        record_decl!(DeferA, "pt::DeferA", RP, E, E, E),
        record_decl!(DeferB, "pt::DeferB", RP, E, E, E),
    ];
    let (registry, mut world) = setup(&records);
    spawn_scripted(&mut world, "pt::DeferA");
    spawn_scripted(&mut world, "pt::DeferB");
    let victim = world.spawn();
    let pa = world.spawn();
    let pb = world.spawn();
    *DEF_VICTIM.lock().unwrap() = Some(victim);
    *DEF_TARGET_A.lock().unwrap() = Some(pa);
    *DEF_TARGET_B.lock().unwrap() = Some(pb);
    attach_all(&mut world, &registry, 2);

    // The documented rule: flush order is ascending script-type-id, so both
    // SetParent commands land every frame and the higher-id type's wins.
    let id_a = registry
        .get(ScriptTypeId::from_name("pt::DeferA"))
        .unwrap()
        .type_id()
        .0;
    let id_b = registry
        .get(ScriptTypeId::from_name("pt::DeferB"))
        .unwrap()
        .type_id()
        .0;
    let expected = if id_a > id_b { pa } else { pb };

    let mut schedule = Schedule::new();
    install_declared_script_nodes(&mut schedule, &registry);
    for _ in 0..3 {
        schedule.run_once(&mut world);
        assert_eq!(
            world.get_component::<Parent>(victim).map(|p| p.0),
            Some(expected),
            "flush order (ascending type id) must be deterministic every frame"
        );
    }

    *DEF_VICTIM.lock().unwrap() = None;
    *DEF_TARGET_A.lock().unwrap() = None;
    *DEF_TARGET_B.lock().unwrap() = None;
}

// ---- Start-once, stage ordering, enabled gating -------------------------------

const EV_START: u8 = b'S';
const EV_UPDATE: u8 = b'U';
const EV_FIXED: u8 = b'F';
const EV_LATE: u8 = b'L';

/// Full-lifecycle declared script logging every callback into its own state.
#[derive(Default, Clone)]
struct DeclTicks {
    starts: u32,
    trace: Vec<u8>,
}
impl Start for DeclTicks {
    fn start(&mut self, _cx: &mut ScriptCtx) {
        self.starts += 1;
        self.trace.push(EV_START);
    }
}
impl Update for DeclTicks {
    fn update(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_UPDATE);
    }
}
impl FixedUpdate for DeclTicks {
    fn fixed_update(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_FIXED);
    }
}
impl LateUpdate for DeclTicks {
    fn late_update(&mut self, _cx: &mut ScriptCtx) {
        self.trace.push(EV_LATE);
    }
}

#[test]
fn start_once_stage_order_and_enabled_gating_hold_for_declared_nodes() {
    let records = [record_decl!(DeclTicks, "pt::DeclTicks", RP, E, E, E)];
    let (registry, mut world) = setup(&records);
    let cid = cid_of(&registry, "pt::DeclTicks");

    let a = spawn_scripted(&mut world, "pt::DeclTicks");
    let gated = spawn_scripted(&mut world, "pt::DeclTicks");
    attach_all(&mut world, &registry, 2);
    world.set_active(gated, false);

    let mut schedule = Schedule::new();
    // All four callbacks -> one node per stage.
    assert_eq!(install_declared_script_nodes(&mut schedule, &registry), 3);

    // Frame 1: Fixed phase sees `a` unstarted (skip); Update fuses Start->Update;
    // Late fires the same frame. The gated entity is skipped everywhere and is
    // *not* marked started.
    schedule.run_once(&mut world);
    // SAFETY: both entities carry DeclTicks' column `cid`.
    assert_eq!(
        unsafe { script::<DeclTicks>(&world, a, cid) }.trace,
        vec![EV_START, EV_UPDATE, EV_LATE],
        "first FixedUpdate defers to the next frame; first LateUpdate is same-frame"
    );
    assert!(unsafe { script::<DeclTicks>(&world, gated, cid) }
        .trace
        .is_empty());

    // Frame 2: `a` now ticks FixedUpdate too, and never re-Starts. A mid-run
    // attach starts on this cycle, not retroactively.
    let late_join = spawn_scripted(&mut world, "pt::DeclTicks");
    attach_all(&mut world, &registry, 1);
    schedule.run_once(&mut world);
    let a_state = unsafe { script::<DeclTicks>(&world, a, cid) };
    assert_eq!(
        a_state.trace,
        vec![EV_START, EV_UPDATE, EV_LATE, EV_FIXED, EV_UPDATE, EV_LATE]
    );
    assert_eq!(a_state.starts, 1, "Start fires exactly once");
    assert_eq!(
        unsafe { script::<DeclTicks>(&world, late_join, cid) }.trace,
        vec![EV_START, EV_UPDATE, EV_LATE]
    );

    // Re-enable the gated entity: it starts fresh on the next frame.
    world.set_active(gated, true);
    schedule.run_once(&mut world);
    let gated_state = unsafe { script::<DeclTicks>(&world, gated, cid) };
    assert_eq!(gated_state.trace, vec![EV_START, EV_UPDATE, EV_LATE]);
    assert_eq!(gated_state.starts, 1);
}

// ---- Mask gating: a tick-only declared type ----------------------------------

#[derive(Default, Clone)]
struct TickOnly {
    fixed: u32,
}
impl FixedUpdate for TickOnly {
    fn fixed_update(&mut self, _cx: &mut ScriptCtx) {
        self.fixed += 1;
    }
}

#[test]
fn tick_only_declared_type_gets_bookkeeping_then_ticks() {
    let records = [record_decl!(TickOnly, "pt::TickOnly", RP, E, E, E)];
    let (registry, mut world) = setup(&records);
    let e = spawn_scripted(&mut world, "pt::TickOnly");
    attach_all(&mut world, &registry, 1);

    let mut schedule = Schedule::new();
    // Update-stage bookkeeping node (no Start/Update thunks) + the fixed node.
    assert_eq!(install_declared_script_nodes(&mut schedule, &registry), 2);

    schedule.run_once(&mut world); // frame 1: unstarted at Fixed, marked at Update
    schedule.run_once(&mut world);
    schedule.run_once(&mut world);

    // SAFETY: `e` carries TickOnly's column.
    assert_eq!(
        unsafe { script::<TickOnly>(&world, e, cid_of(&registry, "pt::TickOnly")) }.fixed,
        2,
        "first FixedUpdate lands the frame after the started checkpoint"
    );
}
