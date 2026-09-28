use core::sync::atomic::{AtomicUsize, Ordering};

use acacia_core::ComponentTypeId;

use super::*;
use crate::change_detection::{ChangeCursor, ChangeRead, ChangeReader, CHANGE_CHUNK_ROWS};
use crate::component::{Health, Position};
use crate::query::filter::{Added, Changed, Deactivated, QueryFilter, With, Without};
use crate::query::policy::{Activity, ActivityPolicyKind, IncludeInactive};
use crate::system::param::Query;

fn position(x: f32) -> Position {
    Position { x, y: 0.0, z: 0.0 }
}

fn setup() -> World {
    let mut world = setup_world();
    world.register_enableable_component::<Position>("Position");
    world.register_enableable_component::<Health>("Health");
    world
}

fn spawn(world: &mut World, x: f32) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, position(x));
    world.add_component(entity, Health { hp: 1 });
    entity
}

fn sorted(mut entities: Vec<Entity>) -> Vec<Entity> {
    entities.sort();
    entities
}

fn active_with<F: QueryFilter<Active>>(world: &World) -> Vec<Entity> {
    let mut seen = Vec::new();
    world.query_each::<Entity, Active, F>(|entity| seen.push(entity));
    sorted(seen)
}

fn all_with<F: QueryFilter<IncludeInactive>>(world: &World) -> Vec<Entity> {
    let mut seen = Vec::new();
    world.query_each::<Entity, IncludeInactive, F>(|(_, entity)| seen.push(entity));
    sorted(seen)
}

fn active_tracked<F: QueryFilter<Active>>(world: &World, reader: &mut ChangeReader) -> Vec<Entity> {
    let mut seen = Vec::new();
    world.query_each_tracked::<Entity, Active, F>(reader, |entity| seen.push(entity));
    sorted(seen)
}

fn all_tracked<F: QueryFilter<IncludeInactive>>(
    world: &World,
    reader: &mut ChangeReader,
) -> Vec<Entity> {
    let mut seen = Vec::new();
    world.query_each_tracked::<Entity, IncludeInactive, F>(reader, |(_, entity)| seen.push(entity));
    sorted(seen)
}

#[test]
fn active_queries_skip_rows_whose_required_component_is_disabled() {
    let mut world = setup();
    let kept = spawn(&mut world, 1.0);
    let disabled = spawn(&mut world, 2.0);
    world.set_component_enabled::<Position>(disabled, false);

    let mut seen = Vec::new();
    world.query_each::<(Entity, &Position), Active, ()>(|(entity, _)| seen.push(entity));
    assert_eq!(seen, vec![kept]);

    let mut health = Vec::new();
    world.query_each::<(Entity, &Health), Active, ()>(|(entity, _)| health.push(entity));
    assert_eq!(sorted(health), sorted(vec![kept, disabled]));
}

#[test]
fn include_inactive_tags_the_rows_active_would_skip() {
    let mut world = setup();
    let kept = spawn(&mut world, 1.0);
    let disabled = spawn(&mut world, 2.0);
    world.set_component_enabled::<Position>(disabled, false);

    let mut seen = Vec::new();
    world.query_each::<(Entity, &Position), IncludeInactive, ()>(|(activity, (entity, _))| {
        seen.push((entity, activity))
    });
    seen.sort_by_key(|(entity, _)| *entity);
    let mut expected = vec![(kept, Activity::Active), (disabled, Activity::Inactive)];
    expected.sort_by_key(|(entity, _)| *entity);
    assert_eq!(seen, expected);

    let mut health = Vec::new();
    world.query_each::<&Health, IncludeInactive, ()>(|(activity, _)| health.push(activity));
    assert_eq!(health, vec![Activity::Active, Activity::Active]);
}

#[test]
fn optional_items_see_a_disabled_component_as_absent_under_active() {
    let mut world = setup();
    let entity = spawn(&mut world, 1.0);
    world.set_component_enabled::<Position>(entity, false);

    let mut active = Vec::new();
    world.query_each::<Option<&Position>, Active, ()>(|position| active.push(position.copied()));
    assert_eq!(active, vec![None]);

    let mut all = Vec::new();
    world.query_each::<Option<&Position>, IncludeInactive, ()>(|(activity, position)| {
        all.push((activity, position.copied()))
    });
    assert_eq!(all, vec![(Activity::Active, Some(position(1.0)))]);

    let mut writable = 0;
    world.query_each_mut::<(Entity, Option<&mut Position>), Active, ()>(|(_, position)| {
        assert!(position.is_none());
        writable += 1;
    });
    assert_eq!(writable, 1);
    assert!(world.is_alive(entity));
}

#[test]
fn with_and_without_follow_the_enable_state_under_active() {
    let mut world = setup();
    let enabled = spawn(&mut world, 1.0);
    let disabled = spawn(&mut world, 2.0);
    let bare = world.spawn();
    world.add_component(bare, Health { hp: 1 });
    world.set_component_enabled::<Position>(disabled, false);

    assert_eq!(active_with::<With<Position>>(&world), vec![enabled]);
    assert_eq!(
        active_with::<(With<Health>, Without<Position>)>(&world),
        sorted(vec![disabled, bare])
    );
    assert_eq!(
        all_with::<With<Position>>(&world),
        sorted(vec![enabled, disabled])
    );
    assert_eq!(all_with::<Without<Position>>(&world), vec![bare]);
}

#[test]
fn with_and_without_skip_or_keep_whole_disabled_chunks() {
    let mut world = setup();
    let rows = CHANGE_CHUNK_ROWS + 3;
    let entities: Vec<Entity> = (0..rows).map(|x| spawn(&mut world, x as f32)).collect();
    for &entity in &entities[..CHANGE_CHUNK_ROWS] {
        world.set_component_enabled::<Position>(entity, false);
    }

    assert_eq!(
        active_with::<With<Position>>(&world),
        sorted(entities[CHANGE_CHUNK_ROWS..].to_vec())
    );
    assert_eq!(
        active_with::<Without<Position>>(&world),
        sorted(entities[..CHANGE_CHUNK_ROWS].to_vec())
    );
}

#[test]
fn enabling_a_component_counts_as_added_and_changed_under_active() {
    let mut world = setup();
    let entity = spawn(&mut world, 1.0);
    let mut changed = ChangeReader::from_cursor(world.change_cursor());
    let mut structural = changed;

    world.set_component_enabled::<Position>(entity, false);
    world.query_each_mut::<&mut Position, IncludeInactive, ()>(|(_, position)| position.x = 5.0);
    assert!(active_tracked::<Changed<Position>>(&world, &mut changed).is_empty());

    world.set_component_enabled::<Position>(entity, true);
    let mut added = changed;
    assert_eq!(
        active_tracked::<Changed<Position>>(&world, &mut changed),
        vec![entity]
    );
    assert_eq!(
        active_tracked::<Added<Position>>(&world, &mut added),
        vec![entity]
    );
    assert!(active_tracked::<Changed<Position>>(&world, &mut changed).is_empty());

    assert_eq!(
        all_tracked::<Changed<Position>>(&world, &mut structural),
        vec![entity]
    );
    world.set_component_enabled::<Position>(entity, false);
    world.set_component_enabled::<Position>(entity, true);
    assert!(all_tracked::<Changed<Position>>(&world, &mut structural).is_empty());
}

#[test]
fn activating_an_entity_does_not_add_its_disabled_components() {
    let mut world = setup();
    let entity = spawn(&mut world, 1.0);
    world.set_active(entity, false);
    world.set_component_enabled::<Position>(entity, false);
    let mut position = ChangeReader::from_cursor(world.change_cursor());
    let mut health = position;

    world.set_active(entity, true);
    assert!(active_tracked::<Added<Position>>(&world, &mut position).is_empty());
    assert_eq!(
        active_tracked::<Added<Health>>(&world, &mut health),
        vec![entity]
    );

    world.set_component_enabled::<Position>(entity, true);
    assert_eq!(
        active_tracked::<Added<Position>>(&world, &mut position),
        vec![entity]
    );
}

#[test]
fn deactivated_reports_a_component_once_whichever_way_it_stopped() {
    let mut world = setup();
    let entity = spawn(&mut world, 1.0);
    let mut position = ChangeReader::from_cursor(world.change_cursor());
    let mut health = position;

    world.set_component_enabled::<Position>(entity, false);
    assert_eq!(
        all_tracked::<Deactivated<Position>>(&world, &mut position),
        vec![entity]
    );
    assert!(all_tracked::<Deactivated<Health>>(&world, &mut health).is_empty());

    world.set_active(entity, false);
    assert!(all_tracked::<Deactivated<Position>>(&world, &mut position).is_empty());
    assert_eq!(
        all_tracked::<Deactivated<Health>>(&world, &mut health),
        vec![entity]
    );
}

#[test]
fn enable_flips_on_an_inactive_entity_are_not_stamped() {
    let mut world = setup();
    let entity = spawn(&mut world, 1.0);
    world.set_active(entity, false);
    let mut teardown = ChangeReader::from_cursor(world.change_cursor());

    world.set_component_enabled::<Position>(entity, false);
    assert!(all_tracked::<Deactivated<Position>>(&world, &mut teardown).is_empty());
}

#[test]
fn parallel_iteration_skips_disabled_components() {
    let mut world = setup();
    let mut expected = 0;
    for index in 0..150 {
        let entity = spawn(&mut world, index as f32);
        if index % 3 == 0 {
            world.set_component_enabled::<Position>(entity, false);
        } else {
            expected += index;
        }
    }

    let read = ChangeRead::new(ChangeCursor::START, world.change_cursor());
    let query =
        Query::<&Position, Active>::acquire(world.archetypes(), None, read, ChangeCursor::START);
    let sum = AtomicUsize::new(0);
    query.par_each(|position| {
        sum.fetch_add(position.x as usize, Ordering::SeqCst);
    });
    assert_eq!(sum.load(Ordering::SeqCst), expected);
}

#[test]
fn raw_iteration_skips_disabled_instances_under_active() {
    let mut world = setup();
    let entity = spawn(&mut world, 1.0);
    world.add_instance(entity, position(2.0));
    world.add_instance(entity, position(3.0));
    let position_id = ComponentTypeId::of::<Position>();
    assert!(world.set_instance_enabled_by_id(entity, position_id, 0, false));
    assert!(world.set_instance_enabled_by_id(entity, position_id, 2, false));

    let instances = |policy: ActivityPolicyKind| {
        let mut xs = Vec::new();
        world.for_each_instance::<Position>(policy, |_, position| xs.push(position.x));
        xs
    };
    assert_eq!(instances(ActivityPolicyKind::Active), vec![2.0]);
    assert_eq!(
        instances(ActivityPolicyKind::IncludeInactive),
        vec![1.0, 2.0, 3.0]
    );

    let mut base = Vec::new();
    world.for_each_component::<Position>(Active, |_, position| base.push(position.x));
    assert!(base.is_empty());
}

#[test]
fn required_component_masks_agree_across_chunk_and_batch_boundaries() {
    let mut world = setup();
    let count = CHANGE_CHUNK_ROWS * 3 + 7;
    let mut expected = Vec::new();
    for index in 0..count {
        let entity = spawn(&mut world, index as f32);
        let position_enabled = index >= CHANGE_CHUNK_ROWS && index % 3 != 0;
        let health_enabled = index % 5 != 0;
        world.set_component_enabled::<Position>(entity, position_enabled);
        world.set_component_enabled::<Health>(entity, health_enabled);
        expected.push(position_enabled && health_enabled);
    }
    let mut flags = Vec::new();
    world.query_each::<(&Position, &Health), IncludeInactive, ()>(|(activity, (position, _))| {
        flags.push((position.x as usize, activity.is_active()));
    });
    assert_eq!(
        flags,
        expected.iter().copied().enumerate().collect::<Vec<_>>()
    );
    world.query_each_mut::<(&Position, &mut Health), Active, ()>(|(_, health)| health.hp = 2);
    world.query_each::<(&Position, &Health), IncludeInactive, ()>(|(_, (position, health))| {
        assert_eq!(health.hp, if expected[position.x as usize] { 2 } else { 1 });
    });
    let read = ChangeRead::new(ChangeCursor::START, world.change_cursor());
    let query = Query::<(&Position, &Health), Active>::acquire(
        world.archetypes(),
        None,
        read,
        ChangeCursor::START,
    );
    let sum = AtomicUsize::new(0);
    query.par_each(|(position, _)| {
        sum.fetch_add(position.x as usize, Ordering::SeqCst);
    });
    let expected_sum: usize = expected
        .iter()
        .enumerate()
        .filter(|(_, enabled)| **enabled)
        .map(|(index, _)| index)
        .sum();
    assert_eq!(sum.load(Ordering::SeqCst), expected_sum);
}

#[test]
fn setting_the_existing_enable_state_does_not_repeat_change_notifications() {
    let mut world = setup();
    let entity = spawn(&mut world, 1.0);
    let mut added = ChangeReader::from_cursor(world.change_cursor());
    let mut changed = added;
    assert!(world.set_component_enabled::<Position>(entity, true));
    assert!(active_tracked::<Added<Position>>(&world, &mut added).is_empty());
    assert!(active_tracked::<Changed<Position>>(&world, &mut changed).is_empty());

    let mut deactivated = added;
    assert!(world.set_component_enabled::<Position>(entity, false));
    assert_eq!(
        all_tracked::<Deactivated<Position>>(&world, &mut deactivated),
        vec![entity]
    );
    assert!(world.set_component_enabled::<Position>(entity, false));
    assert!(all_tracked::<Deactivated<Position>>(&world, &mut deactivated).is_empty());

    assert!(world.set_component_enabled::<Position>(entity, true));
    assert_eq!(
        active_tracked::<Added<Position>>(&world, &mut added),
        vec![entity]
    );
    assert_eq!(
        active_tracked::<Changed<Position>>(&world, &mut changed),
        vec![entity]
    );
    assert!(world.set_component_enabled::<Position>(entity, true));
    assert!(active_tracked::<Added<Position>>(&world, &mut added).is_empty());
    assert!(active_tracked::<Changed<Position>>(&world, &mut changed).is_empty());
}
