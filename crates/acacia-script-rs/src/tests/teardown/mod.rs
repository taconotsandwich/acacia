//! End-to-end tests for the native despawn-teardown observer, driven against a
//! real `acacia-ecs` `World`.
//!
//! Each test installs the observer (or, for the delayed path, lets the world's
//! own despawn choke point fire it), attaches authored scripts through
//! [`attach_pending_native_scripts`], and then despawns entities by various
//! routes (direct despawn, destroy-via-`ScriptCtx`, delayed-destroy expiry),
//! asserting the `OnDisable`-then-`OnDestroy`-then-column-drop ordering, the
//! `lifecycle_active` gate on `OnDisable`, panic isolation, and state pruning.

#[cfg(not(feature = "std"))]
use crate::test_prelude::*;
use alloc::sync::Arc;
use alloc::vec;
use core::cell::Cell;
use std::sync::Mutex;
use std::thread_local;

use acacia_ecs::{Entity, IncludeInactive, World};
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::install_native_script_teardown_observer;
use crate::__private::{AuthoredFieldError, AuthoredScriptFields, DeserializeFields, FieldValue};
use crate::attach::attach_pending_native_scripts;
use crate::callbacks::{OnDestroy, OnDisable, Update};
use crate::ctx::ScriptCtx;
use crate::lifecycle::NativeScriptStates;
use crate::test_support::{record, registry_of, stage, world_with_columns};

/// Give a fixture the trivial (no authored `#[field]`s) deserialize impl.
macro_rules! nofields {
    ($ty:ty) => {
        impl DeserializeFields for $ty {
            fn acacia_deserialize_fields(
                &mut self,
                _f: &AuthoredScriptFields,
            ) -> Result<(), AuthoredFieldError> {
                Ok(())
            }
        }
    };
}

/// How many instances the world's `NativeScriptStates` still tracks.
fn tracked(world: &World) -> usize {
    world
        .get_resource::<NativeScriptStates>()
        .map_or(0, |s| s.tracked())
}

thread_local! {
    static BLOCKING_PROTOTYPE: Cell<Option<Entity>> = const { Cell::new(None) };
    static INSTANTIATE_FAILURE: Cell<Option<StatusCode>> = const { Cell::new(None) };
}

// ---- Fixture: OnDisable -> OnDestroy -> Drop, on a live instance ------------

static BOMB_LOG: Mutex<Vec<char>> = Mutex::new(Vec::new());
static BOMB_HP: Mutex<i32> = Mutex::new(0);

/// Records each teardown event ('D' = OnDisable, 'X' = OnDestroy) and its own
/// `Drop` ('R'). `on_destroy` reads its authored `hp` field to prove the instance
/// is still live - fields readable - when `OnDestroy` fires.
#[derive(Default, Clone)]
struct Bomb {
    hp: i32,
}

impl DeserializeFields for Bomb {
    fn acacia_deserialize_fields(
        &mut self,
        fields: &AuthoredScriptFields,
    ) -> Result<(), AuthoredFieldError> {
        if let Some(v) = <i32 as FieldValue>::read_authored(fields, "hp")? {
            self.hp = v;
        }
        Ok(())
    }
}

impl OnDisable for Bomb {
    fn on_disable(&mut self, _cx: &mut ScriptCtx) {
        BOMB_LOG.lock().unwrap().push('D');
    }
}

impl OnDestroy for Bomb {
    fn on_destroy(&mut self, _cx: &mut ScriptCtx) {
        BOMB_LOG.lock().unwrap().push('X');
        *BOMB_HP.lock().unwrap() = self.hp;
    }
}

impl Drop for Bomb {
    fn drop(&mut self) {
        BOMB_LOG.lock().unwrap().push('R');
    }
}

#[test]
fn on_disable_then_on_destroy_then_column_drop_on_a_live_instance() {
    BOMB_LOG.lock().unwrap().clear();

    let records = [record!(Bomb, "test_game::Bomb")];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    let registry = Arc::new(registry);
    install_native_script_teardown_observer(&mut world, Arc::clone(&registry));

    let e = world.spawn();
    stage(&mut world, e, &[("test_game::Bomb", b"hp = 42\n", true)]);
    assert_eq!(
        attach_pending_native_scripts(&mut world, &registry).attached,
        1
    );
    assert_eq!(tracked(&world), 1);

    assert!(world.despawn(e));

    // OnDisable, then OnDestroy (while live), then the ECS drops the struct -
    // exactly once each, in that order.
    assert_eq!(*BOMB_LOG.lock().unwrap(), vec!['D', 'X', 'R']);
    assert_eq!(
        *BOMB_HP.lock().unwrap(),
        42,
        "OnDestroy saw live authored state"
    );
    assert!(!world.is_alive(e));
    assert_eq!(
        tracked(&world),
        0,
        "the entity's lifecycle state was pruned"
    );
}

// ---- Fixture: OnDisable is gated on lifecycle-active ------------------------

static GHOST_LOG: Mutex<Vec<(Entity, char)>> = Mutex::new(Vec::new());

#[derive(Default, Clone)]
struct Ghost;
nofields!(Ghost);
impl OnDisable for Ghost {
    fn on_disable(&mut self, cx: &mut ScriptCtx) {
        GHOST_LOG.lock().unwrap().push((cx.entity(), 'D'));
    }
}
impl OnDestroy for Ghost {
    fn on_destroy(&mut self, cx: &mut ScriptCtx) {
        GHOST_LOG.lock().unwrap().push((cx.entity(), 'X'));
    }
}

#[test]
fn on_disable_fires_only_for_lifecycle_active_instances() {
    GHOST_LOG.lock().unwrap().clear();

    let records = [record!(Ghost, "test_game::Ghost")];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    let registry = Arc::new(registry);
    install_native_script_teardown_observer(&mut world, Arc::clone(&registry));

    // `active`: attached enabled+active -> OnEnable fired -> lifecycle-active.
    let active = world.spawn();
    stage(&mut world, active, &[("test_game::Ghost", b"", true)]);
    // `disabled`: authored disabled -> OnEnable never fired -> not lifecycle-active.
    let disabled = world.spawn();
    stage(&mut world, disabled, &[("test_game::Ghost", b"", false)]);
    assert_eq!(
        attach_pending_native_scripts(&mut world, &registry).attached,
        2
    );

    assert!(world.despawn(active));
    assert!(world.despawn(disabled));

    let events = |who: Entity| -> Vec<char> {
        GHOST_LOG
            .lock()
            .unwrap()
            .iter()
            .filter(|(e, _)| *e == who)
            .map(|(_, c)| *c)
            .collect()
    };
    assert_eq!(
        events(active),
        vec!['D', 'X'],
        "lifecycle-active: OnDisable then OnDestroy"
    );
    assert_eq!(
        events(disabled),
        vec!['X'],
        "never enabled: OnDestroy only, no unpaired OnDisable"
    );
}

// ---- Fixture: teardown via ScriptCtx::destroy ------------------------------

static SUICIDE_DESTROYS: Mutex<u32> = Mutex::new(0);

#[derive(Default, Clone)]
struct Suicide;
nofields!(Suicide);
impl Update for Suicide {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let me = cx.entity();
        cx.destroy(me);
    }
}
impl OnDestroy for Suicide {
    fn on_destroy(&mut self, _cx: &mut ScriptCtx) {
        *SUICIDE_DESTROYS.lock().unwrap() += 1;
    }
}

#[test]
fn destroy_via_script_ctx_flushes_teardown_exactly_once() {
    *SUICIDE_DESTROYS.lock().unwrap() = 0;

    let records = [record!(Suicide, "test_game::Suicide")];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    let registry = Arc::new(registry);
    install_native_script_teardown_observer(&mut world, Arc::clone(&registry));

    let e = world.spawn();
    stage(&mut world, e, &[("test_game::Suicide", b"", true)]);
    assert_eq!(
        attach_pending_native_scripts(&mut world, &registry).attached,
        1
    );

    // The Update enqueues `destroy(self)`; the runner's post-pass flush despawns
    // it, firing teardown. The retiring guard keeps that from re-entering.
    crate::runners::run_native_update(&mut world, &registry);

    assert!(
        !world.is_alive(e),
        "the self-destroy was flushed after the pass"
    );
    assert_eq!(
        *SUICIDE_DESTROYS.lock().unwrap(),
        1,
        "OnDestroy fired exactly once"
    );
    assert_eq!(tracked(&world), 0);
}

#[derive(acacia_ecs::Component)]
struct UnclonablePrototypeComponent;

#[derive(Default, Clone)]
struct TeardownInstantiator;
nofields!(TeardownInstantiator);
impl OnDestroy for TeardownInstantiator {
    fn on_destroy(&mut self, cx: &mut ScriptCtx) {
        let prototype = BLOCKING_PROTOTYPE.with(Cell::get).expect("prototype set");
        let failure = cx.instantiate(prototype).err();
        INSTANTIATE_FAILURE.with(|status| status.set(failure));
    }
}

#[test]
fn node_destroy_reports_teardown_instantiate_preflight_failure() {
    BLOCKING_PROTOTYPE.with(|prototype| prototype.set(None));
    INSTANTIATE_FAILURE.with(|status| status.set(None));

    let records = [record!(
        TeardownInstantiator,
        "test_game::TeardownInstantiator"
    )];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    let registry = Arc::new(registry);
    install_native_script_teardown_observer(&mut world, Arc::clone(&registry));

    let (prototype, blocker_child, doomed) = {
        let world_guard =
            acacia_scripting_core::ffi::world_ptr::enter_world_ptr(&mut world as *mut World)
                .expect("world pointer must install");
        let prototype =
            Entity::from(acacia_scripting_ffi::ffi::node::acacia_node_create_with_dimension(0));
        let blocker_child =
            Entity::from(acacia_scripting_ffi::ffi::node::acacia_node_create_with_dimension(0));
        let doomed =
            Entity::from(acacia_scripting_ffi::ffi::node::acacia_node_create_with_dimension(0));
        drop(world_guard);
        (prototype, blocker_child, doomed)
    };
    world.register_component::<UnclonablePrototypeComponent>("UnclonablePrototypeComponent");
    world.add_component(blocker_child, UnclonablePrototypeComponent);
    world.set_parent(blocker_child, prototype);
    BLOCKING_PROTOTYPE.with(|stored| stored.set(Some(prototype)));

    stage(
        &mut world,
        doomed,
        &[("test_game::TeardownInstantiator", b"", true)],
    );
    assert_eq!(
        attach_pending_native_scripts(&mut world, &registry).attached,
        1
    );
    let before_entities = world.entities(IncludeInactive).collect::<Vec<_>>();

    let world_guard =
        acacia_scripting_core::ffi::world_ptr::enter_world_ptr(&mut world as *mut World)
            .expect("world pointer must install");
    let status = acacia_scripting_ffi::ffi::node::acacia_node_destroy(FfiEntity::from(doomed));
    drop(world_guard);

    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(
        INSTANTIATE_FAILURE.with(Cell::get),
        Some(StatusCode::InvalidArgument)
    );
    let error = acacia_scripting_core::error_buffer::peek_last_error();
    assert!(error.contains("UnclonablePrototypeComponent"));
    assert!(error.contains("World::register_clonable_component"));
    assert!(world.is_alive(prototype));
    assert!(world.is_alive(blocker_child));
    assert!(!world.is_alive(doomed));
    assert_eq!(
        world.entities(IncludeInactive).collect::<Vec<_>>(),
        before_entities
            .into_iter()
            .filter(|entity| *entity != doomed)
            .collect::<Vec<_>>()
    );
    BLOCKING_PROTOTYPE.with(|prototype| prototype.set(None));
    INSTANTIATE_FAILURE.with(|status| status.set(None));
}

// ---- Fixture: teardown via delayed-destroy expiry --------------------------

static FUSE_DESTROYS: Mutex<u32> = Mutex::new(0);

#[derive(Default, Clone)]
struct Fuse;
nofields!(Fuse);
impl Update for Fuse {
    fn update(&mut self, cx: &mut ScriptCtx) {
        let me = cx.entity();
        cx.destroy_delayed(me, 0.5);
    }
}
impl OnDestroy for Fuse {
    fn on_destroy(&mut self, _cx: &mut ScriptCtx) {
        *FUSE_DESTROYS.lock().unwrap() += 1;
    }
}

#[test]
fn delayed_destroy_expiry_fires_teardown() {
    *FUSE_DESTROYS.lock().unwrap() = 0;

    let records = [record!(Fuse, "test_game::Fuse")];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    let registry = Arc::new(registry);
    install_native_script_teardown_observer(&mut world, Arc::clone(&registry));

    let e = world.spawn();
    stage(&mut world, e, &[("test_game::Fuse", b"", true)]);
    assert_eq!(
        attach_pending_native_scripts(&mut world, &registry).attached,
        1
    );

    // The Update's delayed destroy registers a 0.5s timer at the pass flush; the
    // entity stays alive until the world ticks the timer to zero.
    crate::runners::run_native_update(&mut world, &registry);
    assert!(world.is_alive(e), "delayed destroy has not expired yet");
    assert_eq!(*FUSE_DESTROYS.lock().unwrap(), 0);

    world.tick_delayed_destroys(0.5);
    assert!(!world.is_alive(e), "timer expiry despawned the entity");
    assert_eq!(
        *FUSE_DESTROYS.lock().unwrap(),
        1,
        "teardown fired on delayed expiry"
    );
    assert_eq!(tracked(&world), 0);
}

// ---- Fixtures: a panicking teardown callback does not poison the pass -------

#[cfg(feature = "std")]
static RECORDER_DESTROYS: Mutex<u32> = Mutex::new(0);

#[cfg(feature = "std")]
#[derive(Default, Clone)]
struct Exploder;
#[cfg(feature = "std")]
nofields!(Exploder);
#[cfg(feature = "std")]
impl OnDestroy for Exploder {
    fn on_destroy(&mut self, _cx: &mut ScriptCtx) {
        panic!("boom from a teardown OnDestroy");
    }
}

#[cfg(feature = "std")]
#[derive(Default, Clone)]
struct Recorder;
#[cfg(feature = "std")]
nofields!(Recorder);
#[cfg(feature = "std")]
impl OnDestroy for Recorder {
    fn on_destroy(&mut self, _cx: &mut ScriptCtx) {
        *RECORDER_DESTROYS.lock().unwrap() += 1;
    }
}

#[cfg(feature = "std")]
#[test]
fn a_panicking_teardown_callback_does_not_poison_the_others_and_state_is_pruned() {
    *RECORDER_DESTROYS.lock().unwrap() = 0;

    let records = [
        record!(Exploder, "test_game::Exploder"),
        record!(Recorder, "test_game::Recorder"),
    ];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    let registry = Arc::new(registry);
    install_native_script_teardown_observer(&mut world, Arc::clone(&registry));

    // Both scripts on one entity: a single teardown pass fires both OnDestroys.
    let e = world.spawn();
    stage(
        &mut world,
        e,
        &[
            ("test_game::Exploder", b"", true),
            ("test_game::Recorder", b"", true),
        ],
    );
    assert_eq!(
        attach_pending_native_scripts(&mut world, &registry).attached,
        2
    );
    assert_eq!(tracked(&world), 2);

    assert!(world.despawn(e));

    assert_eq!(
        *RECORDER_DESTROYS.lock().unwrap(),
        1,
        "the non-panicking OnDestroy still ran in the same teardown pass"
    );
    assert!(!world.is_alive(e));
    assert_eq!(tracked(&world), 0, "both instances' state was pruned");
}
