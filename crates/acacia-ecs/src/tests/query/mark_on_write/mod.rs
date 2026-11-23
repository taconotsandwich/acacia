use alloc::vec::Vec;

use acacia_core::Entity;

use super::Mut;
use crate::change_detection::{CHANGE_CHUNK_ROWS, ChangeReader};
use crate::component::Health;
use crate::query::filter::Changed;
use crate::query::policy::Active;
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
    world.query_each_mut::<Mut<Health>, Active, ()>(|health| total += health.hp);

    assert_eq!(total, 6);
    assert!(changed_health(&world, &mut reader).is_empty());
}

#[test]
fn first_write_marks_only_the_written_rows() {
    let mut world = World::new();
    let entities = spawn_health(&mut world, 4);
    let mut reader = ChangeReader::from_cursor(world.change_cursor());

    world.query_each_mut::<Mut<Health>, Active, ()>(|mut health| {
        if health.hp % 2 == 1 {
            health.hp += 10;
            health.hp += 10;
        }
    });

    assert_eq!(
        changed_health(&world, &mut reader),
        [entities[1], entities[3]]
    );
    let hp = |entity| {
        world
            .get_component::<Health>(entity)
            .map(|health| health.hp)
    };
    assert_eq!(hp(entities[2]), Some(2));
    assert_eq!(hp(entities[3]), Some(23));
}

#[test]
fn parallel_writes_mark_only_the_written_rows() {
    fn raise_odd(mut query: Query<Mut<Health>, Active>) {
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
