use super::*;

fn ids() -> (ComponentTypeId, ComponentTypeId) {
    (
        ComponentTypeId::of::<Health>(),
        ComponentTypeId::of::<Armor>(),
    )
}

fn split_access(writes: &[ComponentTypeId], reads: &[ComponentTypeId]) -> Access {
    let mut access = write_access(writes);
    for id in reads {
        access.add_component_read(*id);
    }
    access
}

/// The entity carries `Health` only, so `Armor` is a column it lacks.
fn health_only_world() -> (World, Entity) {
    let mut world = World::new();
    let entity = world.spawn();
    world.insert(entity, Health(7));
    (world, entity)
}

#[test]
fn split_borrow_holds_two_write_columns_at_once() {
    let (mut world, entity) = health_world();
    let (health_id, armor_id) = ids();
    let access = split_access(&[health_id, armor_id], &[]);
    let _debug_scope = debug_access_scope(&access);
    let reader = crate::ChangeReader::from_cursor(world.change_cursor());
    let before = world.change_cursor();

    let cell = WorldAccess::from_world(&mut world);
    let result = cell.with_split_borrow(entity, &access, |mut view| {
        let (mut health, mut armor) = (None, None);
        for (id, slot) in view.writes_mut() {
            if *id == health_id {
                health = slot.typed_mut::<Health>();
            } else if *id == armor_id {
                armor = slot.typed_mut::<Armor>();
            }
        }
        let health = health.expect("health slot");
        let armor = armor.expect("armor slot");
        health.0 += armor.0;
        armor.0 += 10;
        (health.0, armor.0)
    });

    assert_eq!(result, Some((8, 11)));
    assert_eq!(world.get::<Health>(entity).as_deref(), Some(&Health(8)));
    assert_eq!(world.get::<Armor>(entity).as_deref(), Some(&Armor(11)));
    let read = world.change_read(&reader);
    let health_change = world
        .component_change_by_id(entity, health_id, read)
        .expect("health row");
    let armor_change = world
        .component_change_by_id(entity, armor_id, read)
        .expect("armor row");
    assert!(
        health_change.changed && armor_change.changed,
        "both write columns are marked"
    );
    assert!(
        !health_change.added && !armor_change.added,
        "existing rows are changed, not added"
    );
    assert_eq!(
        world.change_cursor().get(),
        before.get() + 1,
        "both marks share one fresh cursor"
    );
}

#[test]
fn split_borrow_holds_a_read_beside_a_write() {
    let (mut world, entity) = health_world();
    let (health_id, armor_id) = ids();
    let access = split_access(&[health_id], &[armor_id]);
    let _debug_scope = debug_access_scope(&access);
    let reader = crate::ChangeReader::from_cursor(world.change_cursor());

    let cell = WorldAccess::from_world(&mut world);
    let result = cell.with_split_borrow(entity, &access, |mut view| {
        let armor = view
            .read(armor_id)
            .expect("armor slot")
            .typed::<Armor>()
            .expect("armor row");
        let health = view
            .write(health_id)
            .expect("health slot")
            .typed_mut::<Health>()
            .expect("health row");
        health.0 -= armor.0;
        let result = (health.0, armor.0);
        assert!(
            view.write(armor_id).is_none(),
            "a read column has no exclusive slot"
        );
        assert!(
            view.read(health_id).is_none(),
            "a write column has no shared slot"
        );
        assert_eq!(view.reads().len(), 1);
        assert_eq!(view.writes_mut().len(), 1);
        result
    });

    assert_eq!(result, Some((6, 1)));
    assert_eq!(world.get::<Health>(entity).as_deref(), Some(&Health(6)));
    let read = world.change_read(&reader);
    assert!(
        world
            .component_change_by_id(entity, health_id, read)
            .expect("health row")
            .changed,
        "the write column is marked"
    );
    assert!(
        !world
            .component_change_by_id(entity, armor_id, read)
            .expect("armor row")
            .changed,
        "a read column is not marked"
    );
}

#[test]
fn split_borrow_without_writes_leaves_the_change_clock_untouched() {
    let (mut world, entity) = health_world();
    let (health_id, armor_id) = ids();
    let access = split_access(&[], &[health_id, armor_id]);
    let _debug_scope = debug_access_scope(&access);
    let before = world.change_cursor();

    let cell = WorldAccess::from_world(&mut world);
    let result = cell.with_split_borrow(entity, &access, |mut view| {
        assert!(view.writes_mut().is_empty());
        let health = view
            .read(health_id)
            .expect("health slot")
            .typed::<Health>()
            .expect("health row");
        let armor = view
            .read(armor_id)
            .expect("armor slot")
            .typed::<Armor>()
            .expect("armor row");
        health.0 + armor.0
    });

    assert_eq!(result, Some(8));
    assert_eq!(world.change_cursor(), before);
}

#[test]
#[should_panic(expected = "acacia_ecs::column::OwnedColumn is already borrowed: component id")]
fn split_borrow_overlapping_request_panics_naming_the_cell() {
    let (mut world, entity) = health_world();
    let (health_id, _) = ids();
    // `merge` is the one way an `Access` declares an id for both writing and
    // reading; `add_component_read` after a write is refused up front.
    let mut access = write_access(&[health_id]);
    let mut reads = Access::new();
    reads.add_component_read(health_id);
    access.merge(&reads);
    let _debug_scope = debug_access_scope(&access);

    let cell = WorldAccess::from_world(&mut world);
    let _: Option<()> = cell.with_split_borrow(entity, &access, |_view| {
        unreachable!("an overlapping request must not run")
    });
}

#[test]
#[should_panic(expected = "acacia_ecs::column::OwnedColumn is already borrowed: component id")]
fn split_borrow_overlap_is_checked_before_the_entity() {
    let (mut world, entity) = health_world();
    let (health_id, _) = ids();
    let mut access = write_access(&[health_id]);
    let mut reads = Access::new();
    reads.add_component_read(health_id);
    access.merge(&reads);
    let _debug_scope = debug_access_scope(&access);
    assert!(world.despawn(entity));

    let cell = WorldAccess::from_world(&mut world);
    let _: Option<()> = cell.with_split_borrow(entity, &access, |_view| ());
}

#[test]
#[should_panic(expected = "acacia_ecs::column::OwnedColumn is already borrowed: component id")]
fn column_set_rejects_a_write_listed_twice() {
    let (health_id, _) = ids();
    let _ = crate::column::ColumnSet::declared([health_id, health_id], []);
}

#[test]
#[should_panic(expected = "acacia_ecs::column::OwnedColumn is already borrowed: component id")]
fn column_set_rejects_a_read_listed_twice() {
    let (health_id, _) = ids();
    let _ = crate::column::ColumnSet::declared([], [health_id, health_id]);
}

#[test]
#[should_panic(expected = "acacia_ecs::column::OwnedColumn is already borrowed")]
fn nested_exclusive_borrow_of_a_held_write_column_panics() {
    let (mut world, entity) = health_world();
    let (health_id, armor_id) = ids();
    let access = split_access(&[health_id, armor_id], &[]);
    let _debug_scope = debug_access_scope(&access);

    let cell = WorldAccess::from_world(&mut world);
    cell.with_split_borrow(entity, &access, |_view| {
        let _ = cell.component_row_mut_by_id(entity, armor_id);
    });
}

#[test]
#[should_panic(expected = "acacia_ecs::column::OwnedColumn is already exclusively borrowed")]
fn nested_shared_borrow_of_a_held_write_column_panics() {
    let (mut world, entity) = health_world();
    let (health_id, armor_id) = ids();
    let access = split_access(&[health_id, armor_id], &[]);
    let _debug_scope = debug_access_scope(&access);

    let cell = WorldAccess::from_world(&mut world);
    cell.with_split_borrow(entity, &access, |_view| {
        drop(cell.get_component::<Health>(entity));
    });
}

#[test]
#[should_panic(expected = "acacia_ecs::column::OwnedColumn is already borrowed")]
fn nested_exclusive_borrow_of_a_held_read_column_panics() {
    let (mut world, entity) = health_world();
    let (health_id, armor_id) = ids();
    let access = split_access(&[health_id], &[armor_id]);
    let _debug_scope = debug_access_scope(&access);

    let cell = WorldAccess::from_world(&mut world);
    cell.with_split_borrow(entity, &access, |_view| {
        let _ = cell.component_row_mut_by_id_unasserted(entity, armor_id);
    });
}

#[test]
fn a_held_read_column_stays_shared_borrowable_inside_the_closure() {
    let (mut world, entity) = health_world();
    let (health_id, armor_id) = ids();
    let access = split_access(&[health_id], &[armor_id]);
    let _debug_scope = debug_access_scope(&access);

    let cell = WorldAccess::from_world(&mut world);
    let result = cell.with_split_borrow(entity, &access, |view| {
        let armor = view
            .read(armor_id)
            .expect("armor slot")
            .typed::<Armor>()
            .expect("armor row");
        let shared = cell.get_component::<Armor>(entity).expect("armor row");
        (armor.0, shared.0)
    });

    assert_eq!(result, Some((1, 1)));
}

#[test]
fn columns_outside_the_request_stay_borrowable_inside_the_closure() {
    let (mut world, entity) = health_world();
    let (health_id, armor_id) = ids();
    let _debug_scope = debug_access_scope(&write_access(&[health_id, armor_id]));
    let request = write_access(&[health_id]);

    let cell = WorldAccess::from_world(&mut world);
    let result = cell.with_split_borrow(entity, &request, |mut view| {
        let health = view
            .write(health_id)
            .expect("health slot")
            .typed_mut::<Health>()
            .expect("health row");
        health.0 += 1;
        let armor = cell
            .with_component_mut_by_id(entity, armor_id, |mut slot| {
                let armor = slot.typed_mut::<Armor>().expect("armor row");
                armor.0 += 1;
                armor.0
            })
            .expect("armor row");
        (health.0, armor)
    });

    assert_eq!(result, Some((8, 2)));
    assert_eq!(world.get::<Health>(entity).as_deref(), Some(&Health(8)));
    assert_eq!(world.get::<Armor>(entity).as_deref(), Some(&Armor(2)));
}

#[test]
fn split_borrow_dead_entity_is_none() {
    let (mut world, entity) = health_world();
    let (health_id, armor_id) = ids();
    let access = split_access(&[health_id], &[armor_id]);
    let _debug_scope = debug_access_scope(&access);
    assert!(world.despawn(entity));

    let cell = WorldAccess::from_world(&mut world);
    let result: Option<()> = cell.with_split_borrow(entity, &access, |_view| {
        unreachable!("the closure must not run for a dead entity")
    });

    assert_eq!(result, None);
}

#[test]
fn split_borrow_missing_write_column_is_none_and_marks_nothing() {
    let (mut world, entity) = health_only_world();
    let (health_id, armor_id) = ids();
    let access = split_access(&[health_id, armor_id], &[]);
    let _debug_scope = debug_access_scope(&access);
    let reader = crate::ChangeReader::from_cursor(world.change_cursor());
    let before = world.change_cursor();

    let cell = WorldAccess::from_world(&mut world);
    let result: Option<()> = cell.with_split_borrow(entity, &access, |_view| {
        unreachable!("the closure must not run without every write column")
    });

    assert_eq!(result, None);
    let read = world.change_read(&reader);
    assert!(
        !world
            .component_change_by_id(entity, health_id, read)
            .expect("health row")
            .changed,
        "a refused borrow marks nothing"
    );
    assert_eq!(
        world.change_cursor(),
        before,
        "a refused borrow leaves the change clock untouched"
    );
}

#[test]
fn split_borrow_skips_a_read_column_the_entity_lacks() {
    let (mut world, entity) = health_only_world();
    let (health_id, armor_id) = ids();
    let access = split_access(&[health_id], &[armor_id]);
    let _debug_scope = debug_access_scope(&access);

    let cell = WorldAccess::from_world(&mut world);
    let result = cell.with_split_borrow(entity, &access, |mut view| {
        assert!(
            view.read(armor_id).is_none(),
            "a read column the entity lacks has no slot"
        );
        assert!(view.reads().is_empty());
        let health = view
            .write(health_id)
            .expect("health slot")
            .typed_mut::<Health>()
            .expect("health row");
        health.0 += 1;
        health.0
    });

    assert_eq!(result, Some(8));
    assert_eq!(world.get::<Health>(entity).as_deref(), Some(&Health(8)));
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "wrote component id")]
fn split_borrow_requires_declared_write_access_per_column() {
    let (mut world, entity) = health_world();
    let (health_id, armor_id) = ids();
    let _debug_scope = debug_access_scope(&write_access(&[health_id]));
    let request = write_access(&[health_id, armor_id]);

    let cell = WorldAccess::from_world(&mut world);
    let _: Option<()> = cell.with_split_borrow(entity, &request, |_view| ());
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "read component id")]
fn split_borrow_requires_declared_read_access_per_column() {
    let (mut world, entity) = health_world();
    let (health_id, armor_id) = ids();
    let _debug_scope = debug_access_scope(&write_access(&[health_id]));
    let request = split_access(&[health_id], &[armor_id]);

    let cell = WorldAccess::from_world(&mut world);
    let _: Option<()> = cell.with_split_borrow(entity, &request, |_view| ());
}
