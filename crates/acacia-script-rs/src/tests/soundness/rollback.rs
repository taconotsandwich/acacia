//! Rollback pins for the exclusive deferred-command window.
//!
//! The attach pass, the despawn teardown observer and the exclusive stage
//! runners dispatch inside a `DeferredWorldScope`: it owns the dispatcher's
//! `&mut World` for the whole pass and lends it back for every use in between,
//! so the rollback in its `Drop` releases the clone roots the discarded
//! commands reserved through that same borrow. No pointer outlives the borrow
//! it came from, and a panic that unwinds through the pass leaves neither a
//! buffered command nor a half-instantiated entity behind. The first pin
//! drives the scope with a callback that reserves a clone and then panics; the
//! second drives the real attach pass and unwinds it from a component hook
//! after a callback reserved.

use alloc::sync::Arc;
use core::cell::Cell;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;
use std::thread_local;

use acacia_ecs::world::ComponentHook;
use acacia_ecs::{Entity, IncludeInactive, World, WorldAccess};
use acacia_scripting_core::script_commands::{self, DeferredWorldScope};

use crate::__private::{AuthoredFieldError, AuthoredScriptFields, DeserializeFields};
use crate::attach::attach_pending_native_scripts;
use crate::callbacks::Awake;
use crate::ctx::{ScriptCtx, ScriptSeams};
use crate::test_support::{cid_of, record, registry_of, stage, world_with_columns};

const INSTANTIATOR: &str = "test_game::Instantiator";
const PANICKING_HOOK: &str = "test_game::PanickingAttachHook";

thread_local! {
    /// The prototype `Instantiator::awake` clones, staged by each test.
    static PROTOTYPE: Cell<Option<Entity>> = const { Cell::new(None) };
    /// The clone root the last `Instantiator::awake` reserved.
    static RESERVED_ROOT: Cell<Option<Entity>> = const { Cell::new(None) };
}

/// Reserves a recursive clone of the staged prototype, then panics.
#[derive(Default, Clone)]
struct Instantiator;

impl DeserializeFields for Instantiator {
    fn acacia_deserialize_fields(
        &mut self,
        _f: &AuthoredScriptFields,
    ) -> Result<(), AuthoredFieldError> {
        Ok(())
    }
}

impl Awake for Instantiator {
    fn awake(&mut self, cx: &mut ScriptCtx) {
        let prototype = PROTOTYPE.with(Cell::get).expect("prototype staged");
        let root = cx.instantiate(prototype).expect("prototype clones");
        RESERVED_ROOT.with(|slot| slot.set(Some(root)));
        panic!("instantiator panics after reserving its clone root");
    }
}

/// A script whose column carries a panicking `on_add` hook, to unwind the
/// attach pass from inside the world after the instantiator ran.
#[derive(Default, Clone)]
struct PanickingAttachHook;

impl DeserializeFields for PanickingAttachHook {
    fn acacia_deserialize_fields(
        &mut self,
        _f: &AuthoredScriptFields,
    ) -> Result<(), AuthoredFieldError> {
        Ok(())
    }
}

fn stage_prototype(world: &mut World) {
    let prototype = world.spawn();
    PROTOTYPE.with(|slot| slot.set(Some(prototype)));
    RESERVED_ROOT.with(|slot| slot.set(None));
}

fn reserved_root() -> Entity {
    RESERVED_ROOT
        .with(Cell::get)
        .expect("the callback reserved a clone root before the unwind")
}

/// The world after the unwind: the reserved root is gone, the window is
/// closed, no command survived, and the entity set is what it was before.
fn assert_rolled_back(world: &World, before: &[Entity]) {
    let root = reserved_root();
    assert!(
        !world.is_alive(root),
        "the rollback releases the reserved clone root"
    );
    assert!(
        !script_commands::is_deferred(),
        "the window closes on the way out"
    );
    assert!(
        script_commands::take_commands().is_empty(),
        "the clone command is discarded"
    );
    assert_eq!(
        world.entities(IncludeInactive).collect::<Vec<_>>(),
        before,
        "the entity set is unchanged"
    );
}

/// A callback that reserves a clone root and panics straight through the scope
/// leaves the world as it was: the scope's `Drop` releases the root through
/// the borrow it owns, and nothing else ever held a pointer past the unwind.
#[test]
fn unwinding_dispatch_releases_the_clone_root_the_callback_reserved() {
    let mut world = World::new();
    stage_prototype(&mut world);
    let entity = world.spawn();
    let before: Vec<Entity> = world.entities(IncludeInactive).collect();
    let seams = ScriptSeams::default();

    let result = catch_unwind(AssertUnwindSafe(|| {
        let mut scope = DeferredWorldScope::enter(&mut world);
        let mut cx = ScriptCtx::new(
            entity,
            0.0,
            0.0,
            0.0,
            WorldAccess::from_shared(&*scope.world()),
            &seams,
        );
        let mut script = Instantiator;
        script.awake(&mut cx);
    }));

    assert!(result.is_err(), "the callback's panic crosses the scope");
    assert_rolled_back(&world, &before);
}

/// The real attach pass, unwound by a component hook after an `Awake` reserved
/// a clone root: the callback's own panic is caught by the dispatch thunk and
/// leaves the command buffered, and only the pass unwinding rolls it back.
#[test]
fn attach_unwind_releases_the_clone_root_an_awake_reserved() {
    let records = [
        record!(Instantiator, INSTANTIATOR),
        record!(PanickingAttachHook, PANICKING_HOOK),
    ];
    let mut registry = registry_of(&records);
    let mut world = world_with_columns(&mut registry);
    world.on_add(
        cid_of(&registry, PANICKING_HOOK),
        ComponentHook {
            label: "panic_during_native_attach",
            callback: Arc::new(|_, _| panic!("injected attach hook panic")),
        },
    );
    stage_prototype(&mut world);
    let instantiates = world.spawn();
    stage(&mut world, instantiates, &[(INSTANTIATOR, b"", true)]);
    let panics = world.spawn();
    stage(&mut world, panics, &[(PANICKING_HOOK, b"", true)]);
    let before: Vec<Entity> = world.entities(IncludeInactive).collect();

    let result = catch_unwind(AssertUnwindSafe(|| {
        attach_pending_native_scripts(&mut world, &registry)
    }));

    assert!(result.is_err(), "the hook's panic unwinds the attach pass");
    assert_rolled_back(&world, &before);
}
