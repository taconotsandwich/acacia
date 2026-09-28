use super::*;
use crate::change_detection::{ChangeCursor, ChangeReader};
use crate::component::{Health, Position};
use crate::query::filter::{Added, Changed, Deactivated, QueryFilter};
use crate::query::policy::{Active, IncludeInactive};

// Deactivated under Active must stay a compile error: this is ambiguous, and
// fails to build, once `Deactivated<T>: QueryFilter<Active>` holds.
const _: fn() = || {
    trait AmbiguousIfActiveFilter<Marker> {
        fn check() {}
    }
    impl<T> AmbiguousIfActiveFilter<()> for T {}
    struct ActiveFilter;
    impl<T: QueryFilter<Active>> AmbiguousIfActiveFilter<ActiveFilter> for T {}
    <Deactivated<Position> as AmbiguousIfActiveFilter<_>>::check();
};

fn position() -> Position {
    Position {
        x: 1.0,
        y: 2.0,
        z: 3.0,
    }
}

fn setup_positions() -> World {
    let mut world = setup_world();
    world.register_component::<Position>("Position");
    world
}

fn spawn_with_position(world: &mut World) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, position());
    entity
}

fn changed_active(world: &World, reader: &mut ChangeReader) -> Vec<Entity> {
    let mut seen = Vec::new();
    world.query_each_tracked::<Entity, Active, Changed<Position>>(reader, |entity| {
        seen.push(entity)
    });
    seen
}

fn added_active(world: &World, reader: &mut ChangeReader) -> Vec<Entity> {
    let mut seen = Vec::new();
    world.query_each_tracked::<Entity, Active, Added<Position>>(reader, |entity| seen.push(entity));
    seen
}

fn changed_or_added_all(world: &World, reader: ChangeReader) -> Vec<Entity> {
    let mut seen = Vec::new();
    let mut changed = reader;
    world.query_each_tracked::<Entity, IncludeInactive, Changed<Position>>(
        &mut changed,
        |(_, entity)| seen.push(entity),
    );
    let mut added = reader;
    world.query_each_tracked::<Entity, IncludeInactive, Added<Position>>(
        &mut added,
        |(_, entity)| seen.push(entity),
    );
    seen
}

fn deactivated(world: &World, reader: &mut ChangeReader) -> Vec<Entity> {
    let mut seen = Vec::new();
    world.query_each_tracked::<Entity, IncludeInactive, Deactivated<Position>>(
        reader,
        |(_, entity)| seen.push(entity),
    );
    seen.sort();
    seen
}

#[test]
fn changes_made_while_inactive_are_seen_on_activation() {
    let mut world = setup_positions();
    let entity = spawn_with_position(&mut world);
    let mut reader = ChangeReader::from_cursor(world.change_cursor());

    world.set_active(entity, false);
    world.add_component(entity, position());
    assert!(changed_active(&world, &mut reader).is_empty());

    world.set_active(entity, true);
    assert_eq!(changed_active(&world, &mut reader), vec![entity]);
    assert!(changed_active(&world, &mut reader).is_empty());
}

#[test]
fn added_fires_again_under_active_when_an_ancestor_is_enabled() {
    let mut world = setup_positions();
    let root = world.spawn();
    let child = spawn_with_position(&mut world);
    world.set_parent(child, root);
    let mut reader = ChangeReader::from_cursor(ChangeCursor::START);
    assert_eq!(added_active(&world, &mut reader), vec![child]);

    world.set_active(root, false);
    assert!(added_active(&world, &mut reader).is_empty());

    world.set_active(root, true);
    assert_eq!(added_active(&world, &mut reader), vec![child]);
    assert!(added_active(&world, &mut reader).is_empty());
}

#[test]
fn include_inactive_change_filters_ignore_activation() {
    let mut world = setup_positions();
    let entity = spawn_with_position(&mut world);
    let reader = ChangeReader::from_cursor(world.change_cursor());

    world.set_active(entity, false);
    world.set_active(entity, true);

    assert!(changed_or_added_all(&world, reader).is_empty());
}

#[test]
fn deactivated_reports_each_row_that_became_inactive_once() {
    let mut world = setup_positions();
    let root = spawn_with_position(&mut world);
    let child = spawn_with_position(&mut world);
    world.set_parent(child, root);
    let mut reader = ChangeReader::from_cursor(world.change_cursor());

    world.set_active(root, false);
    let mut expected = vec![root, child];
    expected.sort();
    assert_eq!(deactivated(&world, &mut reader), expected);
    assert!(deactivated(&world, &mut reader).is_empty());

    world.set_active(root, true);
    assert!(deactivated(&world, &mut reader).is_empty());
}

#[test]
fn toggling_off_and_on_within_one_window_restarts_without_teardown() {
    let mut world = setup_positions();
    let entity = spawn_with_position(&mut world);
    let mut restart = ChangeReader::from_cursor(world.change_cursor());
    let mut teardown = restart;

    world.set_active(entity, false);
    world.set_active(entity, true);

    assert_eq!(changed_active(&world, &mut restart), vec![entity]);
    assert!(deactivated(&world, &mut teardown).is_empty());
}

#[test]
fn toggling_on_and_off_within_one_window_tears_down_without_restart() {
    let mut world = setup_positions();
    let entity = spawn_with_position(&mut world);
    world.set_active(entity, false);
    let mut restart = ChangeReader::from_cursor(world.change_cursor());
    let mut teardown = restart;

    world.set_active(entity, true);
    world.set_active(entity, false);

    assert!(changed_active(&world, &mut restart).is_empty());
    assert_eq!(deactivated(&world, &mut teardown), vec![entity]);
}

#[test]
fn reparenting_across_activity_counts_as_deactivation_and_activation() {
    let mut world = setup_positions();
    let inactive_root = world.spawn();
    world.set_active(inactive_root, false);
    let active_root = world.spawn();
    let child = spawn_with_position(&mut world);
    let mut restart = ChangeReader::from_cursor(world.change_cursor());
    let mut teardown = restart;

    world.set_parent(child, inactive_root);
    assert!(added_active(&world, &mut restart).is_empty());
    assert_eq!(deactivated(&world, &mut teardown), vec![child]);

    world.set_parent(child, active_root);
    assert_eq!(added_active(&world, &mut restart), vec![child]);
    assert!(deactivated(&world, &mut teardown).is_empty());
}

#[test]
fn archetype_moves_keep_a_pending_deactivation() {
    let mut world = setup_positions();
    world.register_component::<Health>("Health");
    let entity = spawn_with_position(&mut world);
    let mut teardown = ChangeReader::from_cursor(world.change_cursor());

    world.set_active(entity, false);
    world.add_component(entity, Health { hp: 1 });

    assert_eq!(deactivated(&world, &mut teardown), vec![entity]);
}
