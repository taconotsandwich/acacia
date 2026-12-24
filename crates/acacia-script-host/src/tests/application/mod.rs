//! End-to-end tests for the native application-signal runner, driven against a
//! real `acacia-ecs` `World`.
//!
//! Each test builds records carrying the crate's real production thunks (via the
//! shared [`crate::test_support`] harness), attaches authored scripts, starts
//! them through the update runner, and then raises a signal directly - so the
//! recipient set, the per-callback split, the started/enabled gate, declared-type
//! coverage, and the quit-before-teardown ordering are all exercised for real.
//!
//! Deciding *whether* a signal is owed lives in `acacia_app::ApplicationSignalCursor`
//! and is tested there; this suite is about who receives one that is.

#[cfg(not(feature = "std"))]
use crate::test_prelude::*;
use alloc::sync::Arc;
use alloc::vec;
use std::sync::Mutex;

use acacia_ecs::{Component, Schedule, World};

use super::run_native_application_signal;
use crate::access::resolve_script_access;
use crate::attach::attach_pending_native_scripts;
use crate::callbacks::{
    OnApplicationFocusGained, OnApplicationFocusLost, OnApplicationQuit, OnApplicationResumed, OnApplicationSuspended,
    OnDestroy, OnDisable, OnLowMemory,
};
use crate::ctx::ScriptCtx;
use crate::export::{AccessList, AccessName, AuthoredFieldError, AuthoredScriptFields, DeserializeFields, access_list};
use crate::mask::Callback;
use crate::parallel::install_declared_script_nodes;
use crate::registry::NativeScriptRegistry;
use crate::registry::records::ScriptRecord;
use crate::runners::run_native_update;
use crate::teardown::install_native_script_teardown_observer;
use crate::test_support::{cid_of, record, registry_of, stage, world_with_columns};

/// Give a fixture the trivial (no authored `#[field]`s) deserialize impl.
macro_rules! nofields {
    ($ty:ty) => {
        impl DeserializeFields for $ty {
            fn acacia_deserialize_fields(&mut self, _f: &AuthoredScriptFields) -> Result<(), AuthoredFieldError> {
                Ok(())
            }
        }
    };
}

/// A [`ScriptRecord`] with real callback slots *and* a declared read axis, so a
/// type that would tick through the parallel runner can be built here (the
/// `record!` harness macro hard-codes empty access).
macro_rules! record_reading_position {
    ($ty:ty, $name:expr) => {{
        use crate::export::*;
        let slots: [crate::registry::records::OptCallbackThunk; 14] = [
            (&Probe::<$ty>(::core::marker::PhantomData)).awake_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_enable_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).start_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).update_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).fixed_update_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).late_update_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_disable_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_destroy_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_application_quit_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_application_focus_gained_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_application_focus_lost_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_application_suspended_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_application_resumed_slot(),
            (&Probe::<$ty>(::core::marker::PhantomData)).on_low_memory_slot(),
        ];
        make_record::<$ty>(
            $name,
            field_deserialize_thunk::<$ty>,
            slots,
            [
                READ_POSITION,
                access_list(&[]),
                access_list(&[]),
                access_list(&[]),
                access_list(&[]),
            ],
            EMPTY_FIELDS,
        )
    }};
}

static POSITION_NAME: [AccessName; 1] = ["Position"];
static READ_POSITION: AccessList = access_list(&POSITION_NAME);

struct Position {
    _x: f32,
}
impl Component for Position {
    const CLONE: acacia_ecs::ComponentClone<Self> = acacia_ecs::ComponentClone::never();

    fn name() -> &'static str {
        "Position"
    }
}

/// Every callback any fixture in this suite observed, in the order it fired.
/// One log for the whole suite, so [`enter`] serializes the tests around it.
static LOG: Mutex<Vec<(&'static str, char)>> = Mutex::new(Vec::new());
static SUITE: Mutex<()> = Mutex::new(());

/// Take the suite lock and start with an empty log. Poison is stepped over: one
/// failing test must not cascade into the others.
fn enter() -> std::sync::MutexGuard<'static, ()> {
    let guard = SUITE.lock().unwrap_or_else(|err| err.into_inner());
    LOG.lock().unwrap_or_else(|err| err.into_inner()).clear();
    guard
}

fn log(name: &'static str, event: char) {
    LOG.lock().unwrap_or_else(|err| err.into_inner()).push((name, event));
}

fn events(name: &'static str) -> Vec<char> {
    whole_log()
        .into_iter()
        .filter(|(who, _)| *who == name)
        .map(|(_, event)| event)
        .collect()
}

fn whole_log() -> Vec<(&'static str, char)> {
    LOG.lock().unwrap_or_else(|err| err.into_inner()).clone()
}

// ---- Fixtures --------------------------------------------------------------

/// Implements every application callback plus teardown, so one instance can
/// witness both the fan-out and its order against `OnDisable`/`OnDestroy`.
#[derive(Default, Clone)]
struct Listener;
nofields!(Listener);
impl OnApplicationQuit for Listener {
    fn on_application_quit(&mut self, _cx: &mut ScriptCtx) {
        log("Listener", 'Q');
    }
}
impl OnApplicationFocusGained for Listener {
    fn on_application_focus_gained(&mut self, _cx: &mut ScriptCtx) {
        log("Listener", 'G');
    }
}
impl OnApplicationFocusLost for Listener {
    fn on_application_focus_lost(&mut self, _cx: &mut ScriptCtx) {
        log("Listener", 'L');
    }
}
impl OnApplicationSuspended for Listener {
    fn on_application_suspended(&mut self, _cx: &mut ScriptCtx) {
        log("Listener", 'S');
    }
}
impl OnApplicationResumed for Listener {
    fn on_application_resumed(&mut self, _cx: &mut ScriptCtx) {
        log("Listener", 'R');
    }
}
impl OnLowMemory for Listener {
    fn on_low_memory(&mut self, _cx: &mut ScriptCtx) {
        log("Listener", 'M');
    }
}
impl OnDisable for Listener {
    fn on_disable(&mut self, _cx: &mut ScriptCtx) {
        log("Listener", 'D');
    }
}
impl OnDestroy for Listener {
    fn on_destroy(&mut self, _cx: &mut ScriptCtx) {
        log("Listener", 'X');
    }
}

/// Opts into quit only: the proof that each signal is its own callback.
#[derive(Default, Clone)]
struct QuitOnly;
nofields!(QuitOnly);
impl OnApplicationQuit for QuitOnly {
    fn on_application_quit(&mut self, _cx: &mut ScriptCtx) {
        log("QuitOnly", 'Q');
    }
}

/// Opts into no application callback at all.
#[derive(Default, Clone)]
struct Deaf;
nofields!(Deaf);

/// A declared-access type - it reads `Position`, so it would tick through the
/// parallel runner - that still opts into an application callback.
#[derive(Default, Clone)]
struct Declared;
nofields!(Declared);
impl OnApplicationQuit for Declared {
    fn on_application_quit(&mut self, _cx: &mut ScriptCtx) {
        log("Declared", 'Q');
    }
}

// ---- Harness ---------------------------------------------------------------

/// Attach `scripts` on fresh entities and run one update, which is what marks
/// them started. Returns the registry and world, both ready for a signal.
fn started_world(records: &[ScriptRecord], scripts: &[&str]) -> (NativeScriptRegistry, World) {
    let mut registry = registry_of(records);
    let mut world = world_with_columns(&mut registry);
    world.register_component::<Position>("Position");
    resolve_script_access(&world, &mut registry).expect("declared access resolves");
    for name in scripts {
        let entity = world.spawn();
        stage(&mut world, entity, &[(name, b"", true)]);
    }
    assert_eq!(
        attach_pending_native_scripts(&mut world, &registry).attached,
        scripts.len()
    );
    run_native_update(&mut world, &registry);
    (registry, world)
}

// ---- Tests -----------------------------------------------------------------

#[test]
fn each_signal_reaches_only_the_scripts_that_implement_it() {
    let _suite = enter();
    let records = [
        record!(Listener, "test_game::Listener"),
        record!(QuitOnly, "test_game::QuitOnly"),
        record!(Deaf, "test_game::Deaf"),
    ];
    let (registry, mut world) = started_world(
        &records,
        &["test_game::Listener", "test_game::QuitOnly", "test_game::Deaf"],
    );

    let gained = run_native_application_signal(&mut world, &registry, Callback::OnApplicationFocusGained);
    let lost = run_native_application_signal(&mut world, &registry, Callback::OnApplicationFocusLost);
    let suspended = run_native_application_signal(&mut world, &registry, Callback::OnApplicationSuspended);
    let resumed = run_native_application_signal(&mut world, &registry, Callback::OnApplicationResumed);
    let low_memory = run_native_application_signal(&mut world, &registry, Callback::OnLowMemory);
    let quit = run_native_application_signal(&mut world, &registry, Callback::OnApplicationQuit);

    assert_eq!(events("Listener"), vec!['G', 'L', 'S', 'R', 'M', 'Q']);
    assert_eq!(
        events("QuitOnly"),
        vec!['Q'],
        "focus, suspend and memory signals are their own callbacks, not a shared one"
    );
    assert_eq!((suspended.invoked, resumed.invoked, low_memory.invoked), (1, 1, 1));
    assert!(events("Deaf").is_empty());
    assert_eq!((gained.invoked, lost.invoked), (1, 1));
    assert_eq!(quit.invoked, 2);
    assert_eq!(
        (gained.columns_scanned, quit.columns_scanned),
        (1, 2),
        "a type without the callback is never scanned"
    );
}

#[test]
fn a_signal_skips_unstarted_and_disabled_instances() {
    let _suite = enter();
    let records = [record!(Listener, "test_game::Listener")];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    world.register_component::<Position>("Position");
    resolve_script_access(&world, &mut registry).expect("declared access resolves");

    let started = world.spawn();
    let disabled = world.spawn();
    for entity in [started, disabled] {
        stage(&mut world, entity, &[("test_game::Listener", b"", true)]);
    }
    assert_eq!(attach_pending_native_scripts(&mut world, &registry).attached, 2);
    run_native_update(&mut world, &registry);
    let cid = cid_of(&registry, "test_game::Listener");
    world.set_instance_enabled_by_id(disabled, cid, 0, false);

    // Attached after the update pass, so this one has never been started.
    let unstarted = world.spawn();
    stage(&mut world, unstarted, &[("test_game::Listener", b"", true)]);
    assert_eq!(attach_pending_native_scripts(&mut world, &registry).attached, 1);

    let report = run_native_application_signal(&mut world, &registry, Callback::OnApplicationQuit);

    assert_eq!(report.invoked, 1, "only the started, enabled instance is told");
    assert_eq!(events("Listener"), vec!['Q']);
}

#[test]
fn a_declared_access_type_still_receives_application_signals() {
    let _suite = enter();
    let records = [
        record_reading_position!(Declared, "test_game::Declared"),
        record!(QuitOnly, "test_game::QuitOnly"),
    ];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    world.register_component::<Position>("Position");
    resolve_script_access(&world, &mut registry).expect("declared access resolves");
    assert!(
        registry
            .get(acacia_scripting_core::ScriptTypeId::from_name("test_game::Declared"))
            .expect("registered")
            .resolved_access()
            .is_some(),
        "the fixture really is declared, not world-exclusive"
    );

    for name in ["test_game::Declared", "test_game::QuitOnly"] {
        let entity = world.spawn();
        stage(&mut world, entity, &[(name, b"", true)]);
    }
    assert_eq!(attach_pending_native_scripts(&mut world, &registry).attached, 2);

    // A declared type is started by its own parallel node, never by the
    // world-exclusive runner - so start each the way production does: the
    // declared one through the schedule, the exclusive one through the runner.
    let mut schedule = Schedule::new();
    assert_eq!(
        install_declared_script_nodes(&mut schedule, &registry),
        1,
        "an application callback alone still earns an update node, for the started bookkeeping it carries"
    );
    schedule.run_once(&mut world);
    run_native_update(&mut world, &registry);

    let report = run_native_application_signal(&mut world, &registry, Callback::OnApplicationQuit);

    assert_eq!(report.invoked, 2);
    assert_eq!(events("Declared"), vec!['Q']);
}

#[test]
fn quit_fires_on_live_state_before_any_teardown() {
    let _suite = enter();
    let records = [record!(Listener, "test_game::Listener")];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    world.register_component::<Position>("Position");
    resolve_script_access(&world, &mut registry).expect("declared access resolves");
    let registry = Arc::new(registry);
    install_native_script_teardown_observer(&mut world, Arc::clone(&registry));

    let entity = world.spawn();
    stage(&mut world, entity, &[("test_game::Listener", b"", true)]);
    assert_eq!(attach_pending_native_scripts(&mut world, &registry).attached, 1);
    run_native_update(&mut world, &registry);

    // The shutdown order the host performs: the frame's signal pass, then the
    // despawn-driven teardown that ends the world.
    run_native_application_signal(&mut world, &registry, Callback::OnApplicationQuit);
    assert!(world.despawn(entity));

    assert_eq!(
        whole_log(),
        vec![("Listener", 'Q'), ("Listener", 'D'), ("Listener", 'X'),],
        "OnApplicationQuit precedes OnDisable and OnDestroy"
    );
}
