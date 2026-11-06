//! Pins for the scoping of the context's component borrows.
//!
//! Every component the context hands a script is now backed by a *live*
//! `acacia-ecs` column guard: a read hands back the guard itself, a write hands
//! back a `&mut T` over a guard the context parks for exactly as long as the
//! reference lives. So an overlapping borrow of that column is refused by the
//! borrow cell - its own designed diagnostic - where the old raw-pointer
//! projections would have aliased the row with no lock held anywhere.
//!
//! The refusals below are all driven from outside the context, because *inside*
//! it the overlap is not expressible: a `&mut T` from `get_mut` / `get_on_mut`
//! keeps `*ctx` exclusively borrowed, so no second reach compiles while it
//! lives, and a structural command needs `&mut ctx` for the same reason (and is
//! deferred regardless, see [`ScriptCtx::instantiate`]). What is left to pin at
//! runtime is what happens when *another* holder of the same world asks for the
//! column - which is exactly the case the old projections got wrong.
//!
//! Nothing here is a threading test: every overlap is created and observed on
//! one thread, in a fixed order.

use super::*;
use crate::access::read_component;

// ---- Helpers ---------------------------------------------------------------

/// A world with `Health` registered as a script column, plus the ids and the
/// two entities carrying it.
struct Fixture {
    world: World,
    health_id: ComponentTypeId,
    entity: Entity,
    other: Entity,
}

fn fixture() -> Fixture {
    let mut world = World::new();
    let health_id = register_script::<Health>(&mut world, "test_game::Health");
    let entity = world.spawn();
    let other = world.spawn();
    attach_value(&mut world, entity, health_id, Health { hp: 7 });
    attach_value(&mut world, other, health_id, Health { hp: 100 });
    Fixture {
        world,
        health_id,
        entity,
        other,
    }
}

/// Run `overlapping` and hand back the borrow cell's own diagnostic, failing
/// the test if the overlap was granted rather than refused.
fn caught(overlapping: impl FnOnce()) -> String {
    let payload = catch_unwind(AssertUnwindSafe(overlapping))
        .expect_err("the overlapping borrow must be refused, not granted");
    payload
        .downcast_ref::<String>()
        .expect("the borrow cell panics with a formatted message")
        .clone()
}

/// A context over `world`, of the exclusive shape the dispatcher builds.
fn ctx_over<'w>(world: &'w World, entity: Entity, seams: &'w ScriptSeams) -> ScriptCtx<'w> {
    ScriptCtx::new(
        entity,
        0.0,
        0.0,
        0.0,
        WorldAccess::from_shared(world),
        seams,
    )
}

// ---- The refusals ----------------------------------------------------------

/// A read guard the script still holds keeps the column read-borrowed, so an
/// exclusive borrow of it raises the cell's `already borrowed` panic instead of
/// writing under the value being read.
#[test]
fn a_read_guard_refuses_an_overlapping_column_write() {
    let f = fixture();
    let seams = ScriptSeams::default();
    let ctx = ctx_over(&f.world, f.entity, &seams);

    let value = ctx.get::<Health>().expect("the row is there");
    assert_eq!(value.hp, 7);

    let message = caught(|| {
        let _ = WorldAccess::from_shared(&f.world)
            .component_row_mut_by_id_unasserted(f.entity, f.health_id);
    });
    assert!(message.contains("already borrowed"), "{message}");
    assert!(message.contains("OwnedColumn"), "{message}");

    // The refused writer landed nothing: the value is still the one read.
    assert_eq!(value.hp, 7);
    drop(value);

    // With the guard gone the very same borrow is granted.
    assert!(
        WorldAccess::from_shared(&f.world)
            .component_row_mut_by_id_unasserted(f.entity, f.health_id)
            .is_some()
    );
}

/// The write guard behind a `&mut T` is parked in the context for as long as
/// the reference lives, so a *read* of that column is refused while the write
/// is in flight - the case the old raw row address could not refuse.
#[test]
fn a_parked_write_row_refuses_an_overlapping_column_read() {
    let f = fixture();
    let seams = ScriptSeams::default();
    let mut ctx = ctx_over(&f.world, f.entity, &seams);

    let value = ctx
        .get_on_mut::<Health>(f.entity)
        .expect("the row is there");
    value.hp = 9;

    let message = caught(|| {
        let _ = read_component::<Health>(WorldAccess::from_shared(&f.world), f.entity, f.health_id);
    });
    assert!(
        message.contains("already exclusively borrowed"),
        "{message}"
    );
    assert!(message.contains("OwnedColumn"), "{message}");

    // The write in flight is untouched by the refusal.
    assert_eq!(value.hp, 9);
}

/// The same parked guard refuses a *second* exclusive borrow: a component
/// borrowed mutably twice panics through the cell rather than handing out two
/// references to one row.
#[test]
fn a_parked_write_row_refuses_a_second_column_write() {
    let f = fixture();
    let seams = ScriptSeams::default();
    let mut ctx = ctx_over(&f.world, f.entity, &seams);

    let value = ctx
        .get_on_mut::<Health>(f.entity)
        .expect("the row is there");
    value.hp = 9;

    // A different *row* of the same column is refused too: the guard covers the
    // whole column, which is the granularity the cell locks at.
    let message = caught(|| {
        let _ = WorldAccess::from_shared(&f.world)
            .component_row_mut_by_id_unasserted(f.other, f.health_id);
    });
    assert!(message.contains("already borrowed"), "{message}");

    assert_eq!(value.hp, 9);
}

// ---- The release ordering --------------------------------------------------

/// The context holds at most one row: every fresh reach releases the parked one
/// first, so two writes to the same column in a row, and a read after a write,
/// are ordinary sequential operations rather than a self-inflicted overlap.
#[test]
fn successive_reaches_release_the_row_the_previous_one_parked() {
    let mut f = fixture();
    f.world.register_component::<Name>("Name");
    // A third entity carries the name, so `entity` and `other` stay in one
    // archetype and their `Health` rows in one column cell.
    let beacon = f.world.spawn();
    f.world.add_component(beacon, Name("beacon".to_string()));

    let seams = ScriptSeams::default();
    let mut ctx = ctx_over(&f.world, f.entity, &seams);

    // Write, then write again into the same column.
    ctx.get_on_mut::<Health>(f.entity).expect("own row").hp = 1;
    ctx.get_on_mut::<Health>(f.other).expect("other row").hp = 2;

    // Read the column the last write is still parked on.
    assert_eq!(ctx.get_on::<Health>(f.entity).expect("own row").hp, 1);
    assert_eq!(ctx.get_on::<Health>(f.other).expect("other row").hp, 2);

    // A name scan reads a different column, but it releases the parked row all
    // the same, so it never runs against a borrow the context itself holds.
    ctx.get_on_mut::<Health>(f.entity).expect("own row").hp = 3;
    assert_eq!(
        ctx.find_node("beacon", ActivityPolicyKind::Active),
        Some(beacon)
    );
    assert_eq!(ctx.get_on::<Health>(f.entity).expect("own row").hp, 3);
}

/// The parked row does not outlive the context: the dispatcher drops the
/// context before it touches the world again, and the column is free the moment
/// it does.
#[test]
fn dropping_the_context_releases_the_parked_row() {
    let f = fixture();
    let seams = ScriptSeams::default();
    {
        let mut ctx = ctx_over(&f.world, f.entity, &seams);
        ctx.get_on_mut::<Health>(f.entity)
            .expect("the row is there")
            .hp = 3;
    }

    assert!(
        WorldAccess::from_shared(&f.world)
            .component_row_mut_by_id_unasserted(f.entity, f.health_id)
            .is_some()
    );
    assert_eq!(
        read_component::<Health>(WorldAccess::from_shared(&f.world), f.entity, f.health_id)
            .expect("the row is there")
            .hp,
        3
    );
}
