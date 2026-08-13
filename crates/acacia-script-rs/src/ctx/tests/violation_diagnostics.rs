// ---- Declared-access violation diagnostics ---------------------------------
//
// The one designed violation shape, asserted verbatim. Building a declared
// context directly (rather than through the parallel runner, which catches and
// logs the panic) lets us read the panic payload back and pin its exact text -
// the single diagnostic authors see when a declared script reaches out of view.
use acacia_ecs::{Access, Component, World, WorldAccess};

use super::super::ScriptCtx;
use super::ScriptSeams;
use crate::mask::Callback;

// Registered-but-never-valued marker components: the violation fires on the
// access check, before any column data is touched, so these need no fields.
#[derive(Default, Clone)]
struct Position;
impl Component for Position {
    fn name() -> &'static str {
        "Position"
    }
}

#[derive(Default, Clone)]
struct Velocity;
impl Component for Velocity {
    fn name() -> &'static str {
        "Velocity"
    }
}

/// Catch the panic from `f` and return its message. Every designed violation
/// is a `panic!` with a formatted `String` payload, so the downcast holds.
fn caught_message(f: impl FnOnce()) -> String {
    let payload = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .expect_err("operation must raise the designed violation");
    payload
        .downcast_ref::<String>()
        .expect("violation payload is a formatted String")
        .clone()
}

#[test]
fn undeclared_component_read_names_the_component_and_fix_verbatim() {
    let mut world = World::new();
    let pos = world.register_component::<Position>("Position");
    world.register_component::<Velocity>("Velocity");
    let entity = world.spawn();

    // Declares read(Position) and nothing else, so reading Velocity violates.
    let mut access = Access::new();
    access.add_component_read(pos);
    let seams = ScriptSeams::default();

    // SAFETY: the declared context is the only user of `world`, remains on
    // this thread, and is dropped before `world` is accessed again.
    let cell = unsafe { WorldAccess::from_world(&mut world) };
    // SAFETY: `cell` wraps the live `world`; `access` and `seams` outlive
    // `ctx`, and nothing else touches `world` while the cell is held.
    let ctx = unsafe {
        ScriptCtx::new_declared(
            entity,
            0.0,
            0.0,
            0.0,
            cell,
            &access,
            &seams,
            "test_game::Mover",
            Callback::Update,
        )
    };

    let expected = format!(
        "declared Rust script `test_game::Mover` tried to read component `Velocity` in \
         Update on {entity:?}, but its `#[script(access(..))]` does not declare it; add \
         `read(Velocity)` to the access list on `test_game::Mover`"
    );
    let msg = caught_message(|| {
        let _ = ctx.get_on::<Velocity>(entity);
    });
    assert_eq!(msg, expected);
}

#[test]
fn undeclared_component_write_names_the_write_clause_verbatim() {
    let mut world = World::new();
    let pos = world.register_component::<Position>("Position");
    let entity = world.spawn();

    // Declares only read(Position); mutating it needs write(Position).
    let mut access = Access::new();
    access.add_component_read(pos);
    let seams = ScriptSeams::default();
    // SAFETY: the declared context is the only user of `world`, remains on
    // this thread, and is dropped before `world` is accessed again.
    let cell = unsafe { WorldAccess::from_world(&mut world) };
    let mut ctx = unsafe {
        ScriptCtx::new_declared(
            entity,
            0.0,
            0.0,
            0.0,
            cell,
            &access,
            &seams,
            "test_game::Mover",
            Callback::Update,
        )
    };

    let expected = format!(
        "declared Rust script `test_game::Mover` tried to write component `Position` in \
         Update on {entity:?}, but its `#[script(access(..))]` does not declare it; add \
         `write(Position)` to the access list on `test_game::Mover`"
    );
    let msg = caught_message(|| {
        let _ = ctx.get_on_mut::<Position>(entity);
    });
    assert_eq!(msg, expected);
}

#[test]
fn declared_instantiate_raises_the_structural_violation_with_guidance() {
    let mut world = World::new();
    let entity = world.spawn();
    let proto = world.spawn();

    let access = Access::new();
    let seams = ScriptSeams::default();
    // SAFETY: the declared context is the only user of `world`, remains on
    // this thread, and is dropped before `world` is accessed again.
    let cell = unsafe { WorldAccess::from_world(&mut world) };
    let mut ctx = unsafe {
        ScriptCtx::new_declared(
            entity,
            0.0,
            0.0,
            0.0,
            cell,
            &access,
            &seams,
            "test_game::Spawner",
            Callback::Update,
        )
    };

    let msg = caught_message(|| {
        let _ = ctx.instantiate(proto);
    });
    // The structural shape names the op and points at the exclusive escape
    // hatch; assert the load-bearing pieces (the guidance tail is long).
    let prefix = format!(
        "declared Rust script `test_game::Spawner` called `instantiate` in Update on \
         {entity:?}, which has no sound declared-access form;"
    );
    assert!(
        msg.starts_with(&prefix),
        "unexpected structural-violation prefix: {msg}"
    );
    assert!(msg.contains("Reserve entities from a world-exclusive lifecycle callback"));
    assert!(msg.contains("make this script exclusive by removing its `#[script(access(..))]`."));
}
