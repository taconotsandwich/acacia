//! Characterization of what a scoped borrow refuses.
//!
//! The scoped accessors -- [`WorldAccess::with_component_mut_by_id`] for one
//! column and [`WorldAccess::with_split_borrow`] for a declared set -- hold a
//! real column guard for the whole of their closure, and a resource borrow
//! holds its `BorrowCell` guard for the life of the returned handle. This
//! module pins what an overlapping second borrow does in both cases: it
//! panics, and the message names the cell. A disjoint set is the control: two
//! different columns and one resource are held together and their writes are
//! visible afterwards.
//!
//! These tests are the baseline the safety work is measured against, so every
//! panic case asserts the message text, not just that a panic happened.

use super::*;

#[derive(Debug, PartialEq)]
struct Hits(i32);

impl crate::Component for Hits {
    const CLONE: crate::ComponentClone<Self> = crate::ComponentClone::never();

    fn name() -> &'static str {
        "Hits"
    }
}

#[derive(Debug, PartialEq)]
struct Shield(i32);

impl crate::Component for Shield {
    const CLONE: crate::ComponentClone<Self> = crate::ComponentClone::never();

    fn name() -> &'static str {
        "Shield"
    }
}

#[derive(Debug, PartialEq)]
struct Tally(i32);

impl Resource for Tally {}

fn ids() -> (ComponentTypeId, ComponentTypeId) {
    (ComponentTypeId::of::<Hits>(), ComponentTypeId::of::<Shield>())
}

/// One entity carrying both columns, plus the resource every test declares.
fn scoped_world() -> (World, Entity) {
    let mut world = World::new();
    world.insert_resource(Tally(0));
    let entity = world.spawn();
    world.insert(entity, Hits(3));
    world.insert(entity, Shield(5));
    (world, entity)
}

/// Write access to both columns and to the resource, so the debug access
/// assertions never mask the borrow panic under test.
fn scoped_access() -> Access {
    let (hits, shield) = ids();
    let mut access = Access::new();
    access.add_component_write(hits);
    access.add_component_write(shield);
    access.add_resource_write(core::any::TypeId::of::<Tally>());
    access
}

#[test]
#[should_panic(expected = "acacia_ecs::column::OwnedColumn is already borrowed")]
fn a_second_scoped_borrow_of_a_held_column_panics_naming_the_cell() {
    let (mut world, entity) = scoped_world();
    let (hits, _) = ids();
    let _debug_scope = debug_access_scope(&scoped_access());

    let cell = WorldAccess::from_world(&mut world);
    cell.with_component_mut_by_id(entity, hits, |_slot| {
        let _: Option<()> = cell.with_component_mut_by_id(entity, hits, |_slot| {
            unreachable!("an overlapping exclusive borrow must not run")
        });
    });
}

#[test]
#[should_panic(expected = "acacia_ecs::column::OwnedColumn is already exclusively borrowed")]
fn a_shared_scoped_borrow_of_a_held_column_panics_naming_the_cell() {
    let (mut world, entity) = scoped_world();
    let (hits, _) = ids();
    let _debug_scope = debug_access_scope(&scoped_access());
    // Requesting the held column for reading is still an overlap: the outer
    // guard is exclusive, so the shared guard cannot be taken.
    let mut request = Access::new();
    request.add_component_read(hits);

    let cell = WorldAccess::from_world(&mut world);
    cell.with_component_mut_by_id(entity, hits, |_slot| {
        let _: Option<()> = cell.with_split_borrow(entity, &request, |_view| {
            unreachable!("an overlapping shared borrow must not run")
        });
    });
}

#[test]
fn a_column_is_borrowable_again_once_the_scope_ends() {
    let (mut world, entity) = scoped_world();
    let (hits, _) = ids();
    let _debug_scope = debug_access_scope(&scoped_access());

    let cell = WorldAccess::from_world(&mut world);
    assert_eq!(
        cell.with_component_mut_by_id(entity, hits, |mut slot| {
            slot.typed_mut::<Hits>().expect("hits row").0 += 1;
        }),
        Some(())
    );
    let after = cell.with_component_mut_by_id(entity, hits, |mut slot| slot.typed_mut::<Hits>().expect("hits row").0);

    assert_eq!(
        after,
        Some(4),
        "the guard is released with the scope, so the overlap panic is about \
         overlap alone"
    );
}

#[test]
#[should_panic(expected = "Tally is already borrowed")]
fn a_second_exclusive_borrow_of_a_held_resource_panics_naming_the_cell() {
    let (mut world, _entity) = scoped_world();
    let _debug_scope = debug_access_scope(&scoped_access());

    let cell = WorldAccess::from_world(&mut world);
    let _held = cell.get_resource_mut::<Tally>().expect("tally resource");
    let _ = cell.get_resource_mut::<Tally>();
}

#[test]
#[should_panic(expected = "Tally is already exclusively borrowed")]
fn a_shared_borrow_of_a_held_resource_panics_naming_the_cell() {
    let (mut world, _entity) = scoped_world();
    let _debug_scope = debug_access_scope(&scoped_access());

    let cell = WorldAccess::from_world(&mut world);
    let _held = cell.get_resource_mut::<Tally>().expect("tally resource");
    let _ = cell.get_resource::<Tally>();
}

#[test]
fn a_resource_is_borrowable_again_once_the_handle_is_dropped() {
    let (mut world, _entity) = scoped_world();
    let _debug_scope = debug_access_scope(&scoped_access());

    let cell = WorldAccess::from_world(&mut world);
    {
        let mut held = cell.get_resource_mut::<Tally>().expect("tally resource");
        held.0 = 6;
    }

    assert_eq!(
        cell.get_resource::<Tally>().as_deref(),
        Some(&Tally(6)),
        "the resource guard ends with its handle"
    );
}

#[test]
fn disjoint_columns_and_a_resource_are_held_together() {
    let (mut world, entity) = scoped_world();
    let (hits, shield) = ids();
    let _debug_scope = debug_access_scope(&scoped_access());
    let mut request = Access::new();
    request.add_component_write(hits);
    request.add_component_write(shield);

    let observed = {
        let cell = WorldAccess::from_world(&mut world);
        // The resource guard is live for the whole split borrow below.
        let mut tally = cell.get_resource_mut::<Tally>().expect("tally resource");
        cell.with_split_borrow(entity, &request, |mut view| {
            assert_eq!(view.writes_mut().len(), 2, "both columns are guarded at once");
            let hits_row = view
                .write(hits)
                .expect("hits slot")
                .typed_mut::<Hits>()
                .expect("hits row");
            hits_row.0 += 1;
            let hits_value = hits_row.0;
            let shield_row = view
                .write(shield)
                .expect("shield slot")
                .typed_mut::<Shield>()
                .expect("shield row");
            shield_row.0 += 2;
            let shield_value = shield_row.0;
            tally.0 = hits_value + shield_value;
            (hits_value, shield_value)
        })
    };

    assert_eq!(observed, Some((4, 7)));
    assert_eq!(world.get::<Hits>(entity).as_deref(), Some(&Hits(4)));
    assert_eq!(world.get::<Shield>(entity).as_deref(), Some(&Shield(7)));
    assert_eq!(world.get_resource::<Tally>().as_deref(), Some(&Tally(11)));
}
