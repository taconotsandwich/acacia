use super::*;
use crate::component::{Health, Position};
use crate::query::fetch::ReadOnlyWorldQuery;
use crate::query::filter::{QueryFilter, With, Without};
use crate::query::policy::{Activity, IncludeInactive};

fn position(x: f32) -> Position {
    Position { x, y: 0.0, z: 0.0 }
}

fn setup() -> World {
    let mut world = setup_world();
    world.register_component::<Position>("Position");
    world.register_component::<Health>("Health");
    world
}

fn spawn(world: &mut World, x: f32) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, position(x));
    world.add_component(entity, Health { hp: 1 });
    entity
}

/// Whether `query_each` visits `entity` under `Active`, next to whether
/// `query_one` finds it.
fn active_visits<Q: ReadOnlyWorldQuery, F: QueryFilter<Active>>(
    world: &World,
    entity: Entity,
) -> (bool, bool) {
    let mut each = false;
    world.query_each::<(Entity, Q), Active, F>(|(seen, _)| each |= seen == entity);
    (each, world.query_one::<Q, Active, F>(entity).is_some())
}

/// The activity `query_each` reports for `entity` under `IncludeInactive`,
/// next to the one `query_one` reports.
fn all_activity<Q: ReadOnlyWorldQuery, F: QueryFilter<IncludeInactive>>(
    world: &World,
    entity: Entity,
) -> (Option<Activity>, Option<Activity>) {
    let mut each = None;
    world.query_each::<(Entity, Q), IncludeInactive, F>(|(activity, (seen, _))| {
        if seen == entity {
            each = Some(activity);
        }
    });
    let one = world
        .query_one::<Q, IncludeInactive, F>(entity)
        .map(|row| row.get().0);
    (each, one)
}

#[test]
fn query_one_skips_a_disabled_required_component_like_query_each() {
    let mut world = setup();
    let entity = spawn(&mut world, 1.0);
    world.set_component_enabled::<Position>(entity, false);

    assert_eq!(
        active_visits::<&Position, ()>(&world, entity),
        (false, false)
    );
    assert_eq!(active_visits::<&Health, ()>(&world, entity), (true, true));
    assert_eq!(
        all_activity::<&Position, ()>(&world, entity),
        (Some(Activity::Inactive), Some(Activity::Inactive))
    );

    world.set_component_enabled::<Position>(entity, true);
    let one = world.query_one::<&Position, Active, ()>(entity);
    assert_eq!(one.map(|row| *row.get()), Some(position(1.0)));
}

#[test]
fn query_one_skips_an_entity_under_an_inactive_ancestor_like_query_each() {
    let mut world = setup();
    let parent = world.spawn();
    let child = spawn(&mut world, 1.0);
    world.set_parent(child, parent);
    world.set_active(parent, false);

    assert_eq!(
        active_visits::<&Position, ()>(&world, child),
        (false, false)
    );
    assert_eq!(active_visits::<Entity, ()>(&world, parent), (false, false));
    assert_eq!(
        all_activity::<&Position, ()>(&world, child),
        (Some(Activity::Inactive), Some(Activity::Inactive))
    );

    world.set_active(parent, true);
    assert_eq!(active_visits::<&Position, ()>(&world, child), (true, true));
}

#[test]
fn query_one_reads_a_disabled_optional_component_as_none_like_query_each() {
    let mut world = setup();
    let entity = spawn(&mut world, 1.0);
    world.set_component_enabled::<Position>(entity, false);

    let mut each = Vec::new();
    world.query_each::<Option<&Position>, Active, ()>(|position| each.push(position.copied()));
    let one = world
        .query_one::<Option<&Position>, Active, ()>(entity)
        .map(|row| row.get().copied());
    assert_eq!(each, vec![None]);
    assert_eq!(one, Some(None));

    let one = world
        .query_one::<Option<&Position>, IncludeInactive, ()>(entity)
        .map(|row| row.get().1.copied());
    assert_eq!(one, Some(Some(position(1.0))));
}

#[test]
fn query_one_applies_with_and_without_to_the_enable_state_like_query_each() {
    let mut world = setup();
    let enabled = spawn(&mut world, 1.0);
    let disabled = spawn(&mut world, 2.0);
    let bare = world.spawn();
    world.add_component(bare, Health { hp: 1 });
    world.set_component_enabled::<Position>(disabled, false);

    for (entity, with) in [(enabled, true), (disabled, false), (bare, false)] {
        assert_eq!(
            active_visits::<(), With<Position>>(&world, entity),
            (with, with)
        );
        assert_eq!(
            active_visits::<&Health, Without<Position>>(&world, entity),
            (!with, !with)
        );
    }
    assert_eq!(
        all_activity::<(), With<Position>>(&world, disabled),
        (Some(Activity::Active), Some(Activity::Active))
    );
}

#[test]
fn query_one_mut_writes_only_a_row_the_query_visits() {
    let mut world = setup();
    let entity = spawn(&mut world, 1.0);

    if let Some(mut row) = world.query_one_mut::<&mut Health, Active, ()>(entity) {
        row.get_mut().hp = 7;
    }
    assert_eq!(
        world.get::<Health>(entity).as_deref(),
        Some(&Health { hp: 7 })
    );

    world.set_component_enabled::<Health>(entity, false);
    assert!(
        world
            .query_one_mut::<&mut Health, Active, ()>(entity)
            .is_none()
    );
}

#[test]
fn query_one_finds_nothing_for_a_dead_or_unmatched_entity() {
    let mut world = setup();
    let entity = spawn(&mut world, 1.0);
    let bare = world.spawn();
    world.despawn(entity);

    assert!(world.query_one::<&Position, Active, ()>(entity).is_none());
    assert!(world.query_one::<&Position, Active, ()>(bare).is_none());
    assert_eq!(active_visits::<Entity, ()>(&world, bare), (true, true));
}
