use alloc::vec::Vec;

use acacia_core::Entity;

use crate::change_detection::{CHANGE_CHUNK_ROWS, ChangeReader};
use crate::component::Health;
use crate::query::filter::Changed;
use crate::query::policy::{Active, IncludeInactive};
use crate::schedule::{Phase, Schedule};
use crate::system::param::Query;
use crate::world::World;

fn spawn_health(world: &mut World, count: usize) -> Vec<Entity> {
    (0..count)
        .map(|hp| {
            let entity = world.spawn();
            world.insert(entity, Health { hp: hp as u32 });
            entity
        })
        .collect()
}

fn changed_health(world: &World, reader: &mut ChangeReader) -> Vec<Entity> {
    let mut changed = Vec::new();
    world.query_each_tracked::<Entity, Active, Changed<Health>>(reader, |entity| {
        changed.push(entity);
    });
    changed
}

#[test]
fn reading_leaves_rows_unchanged() {
    let mut world = World::new();
    spawn_health(&mut world, 4);
    let mut reader = ChangeReader::from_cursor(world.change_cursor());

    let mut total = 0;
    world.query_each_mut::<&mut Health, Active, ()>(|health| total += health.hp);

    assert_eq!(total, 6);
    assert!(changed_health(&world, &mut reader).is_empty());
}

#[test]
fn first_write_marks_only_the_written_rows() {
    let mut world = World::new();
    let entities = spawn_health(&mut world, 4);
    let mut reader = ChangeReader::from_cursor(world.change_cursor());

    world.query_each_mut::<&mut Health, Active, ()>(|mut health| {
        if health.hp % 2 == 1 {
            health.hp += 10;
            health.hp += 10;
        }
    });

    assert_eq!(changed_health(&world, &mut reader), [entities[1], entities[3]]);
    let hp = |entity| world.get_component::<Health>(entity).map(|health| health.hp);
    assert_eq!(hp(entities[2]), Some(2));
    assert_eq!(hp(entities[3]), Some(23));
}

#[test]
fn an_optional_term_marks_only_the_written_rows() {
    let mut world = World::new();
    let entities = spawn_health(&mut world, 3);
    let mut reader = ChangeReader::from_cursor(world.change_cursor());

    world.query_each_mut::<Option<&mut Health>, Active, ()>(|health| {
        if let Some(mut health) = health
            && health.hp == 1
        {
            health.hp = 11;
        }
    });

    assert_eq!(changed_health(&world, &mut reader), [entities[1]]);
}

#[test]
fn write_if_changed_marks_only_a_row_whose_value_differs() {
    let mut world = World::new();
    let entities = spawn_health(&mut world, 3);
    let mut reader = ChangeReader::from_cursor(world.change_cursor());

    let mut stored = Vec::new();
    world.query_each_mut::<&mut Health, Active, ()>(|mut health| {
        stored.push(health.write_if_changed(Health { hp: 1 }));
    });

    assert_eq!(stored, [true, false, true]);
    assert_eq!(changed_health(&world, &mut reader), [entities[0], entities[2]]);
    let hp = |entity: &Entity| world.get_component::<Health>(*entity).map(|health| health.hp);
    assert_eq!(entities.iter().map(hp).collect::<Vec<_>>(), [Some(1); 3]);
}

#[test]
fn mark_changed_marks_a_row_it_does_not_write() {
    let mut world = World::new();
    let entities = spawn_health(&mut world, 3);
    let mut reader = ChangeReader::from_cursor(world.change_cursor());

    world.query_each_mut::<&mut Health, Active, ()>(|mut health| {
        if health.hp == 2 {
            health.mark_changed();
        }
    });

    assert_eq!(changed_health(&world, &mut reader), [entities[2]]);
    let hp = |entity| world.get_component::<Health>(entity).map(|health| health.hp);
    assert_eq!(hp(entities[2]), Some(2));
}

#[test]
fn into_inner_marks_the_row_and_outlives_the_lookup() {
    let mut world = World::new();
    let entities = spawn_health(&mut world, 3);
    let mut reader = ChangeReader::from_cursor(world.change_cursor());

    fn plain(world: &mut World, entity: Entity) -> Option<&mut Health> {
        world
            .get_component_mut::<Health>(entity)
            .map(|health| health.into_inner())
    }
    let health = plain(&mut world, entities[1]).expect("the entity has health");
    assert_eq!(health.hp, 1);

    assert_eq!(changed_health(&world, &mut reader), [entities[1]]);
}

#[test]
fn a_world_lookup_marks_only_the_row_it_writes() {
    let mut world = World::new();
    let entities = spawn_health(&mut world, 4);
    let mut reader = ChangeReader::from_cursor(world.change_cursor());

    let read = world.get_component_mut::<Health>(entities[0]).map(|health| health.hp);
    assert_eq!(read, Some(0));
    world.get_component_mut::<Health>(entities[1]).unwrap().hp = 10;
    let same = Health { hp: 2 };
    assert!(
        !world
            .get_component_mut::<Health>(entities[2])
            .unwrap()
            .write_if_changed(same)
    );
    let other = Health { hp: 30 };
    assert!(world.get_mut::<Health>(entities[3]).unwrap().write_if_changed(other));

    assert_eq!(changed_health(&world, &mut reader), [entities[1], entities[3]]);
}

#[test]
fn a_visit_of_every_row_marks_only_the_rows_it_writes() {
    let mut world = World::new();
    let entities = spawn_health(&mut world, 3);
    let mut reader = ChangeReader::from_cursor(world.change_cursor());

    world.for_each_component_mut::<Health>(IncludeInactive, |_, mut health| {
        if health.hp == 1 {
            health.hp = 100;
        }
    });

    assert_eq!(changed_health(&world, &mut reader), [entities[1]]);
    let hp = |entity| world.get_component::<Health>(entity).map(|health| health.hp);
    assert_eq!(hp(entities[1]), Some(100));
}

#[test]
fn parallel_writes_mark_only_the_written_rows() {
    fn raise_odd(mut query: Query<&mut Health, Active>) {
        query.par_each_mut(|mut health| {
            if health.hp % 2 == 1 {
                health.hp += 10;
            }
        });
    }

    let mut world = World::new();
    let entities = spawn_health(&mut world, CHANGE_CHUNK_ROWS * 4 + 3);
    let mut reader = ChangeReader::from_cursor(world.change_cursor());

    let mut schedule = Schedule::new();
    schedule.add_system(Phase::Update, raise_odd);
    schedule.run_once(&mut world);

    let odd: Vec<_> = entities.iter().copied().skip(1).step_by(2).collect();
    assert_eq!(changed_health(&world, &mut reader), odd);
}
