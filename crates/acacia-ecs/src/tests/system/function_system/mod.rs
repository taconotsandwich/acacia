use acacia_core::Entity;

use crate::component::{Health, Position, Velocity};
use crate::query::filter::{Added, Changed};
use crate::query::policy::Active;
use crate::resource::Resource;
use crate::system::param::{Query, Res, ResMut};

use super::*;

struct GameTime {
    dt: f32,
}
impl Resource for GameTime {}

struct Score {
    points: u32,
}
impl Resource for Score {}

#[test]
fn zero_param_system() {
    fn my_system() {}
    let mut sys = my_system.into_system();
    let mut world = World::new();
    sys.initialize(&mut world);
    sys.run(&mut world);
}

#[test]
fn query_system_iterates() {
    fn count_positions(query: Query<&Position, Active>) {
        let mut count = 0;
        for _pos in query.iter() {
            count += 1;
        }
        assert_eq!(count, 2);
    }
    let mut world = World::new();
    let e1 = world.spawn();
    world.insert(
        e1,
        Position {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        },
    );
    let e2 = world.spawn();
    world.insert(
        e2,
        Position {
            x: 2.0,
            y: 0.0,
            z: 0.0,
        },
    );

    let mut sys = count_positions.into_system();
    sys.initialize(&mut world);
    sys.run(&mut world);
}

#[test]
fn res_system_reads_resource() {
    fn read_time(time: Res<GameTime>) {
        assert_eq!(time.dt, 0.016);
    }
    let mut world = World::new();
    world.insert_resource(GameTime { dt: 0.016 });

    let mut sys = read_time.into_system();
    sys.initialize(&mut world);
    sys.run(&mut world);
}

#[test]
fn res_mut_system_modifies_resource() {
    fn increment_score(mut score: ResMut<Score>) {
        score.points += 10;
    }
    let mut world = World::new();
    world.insert_resource(Score { points: 0 });

    let mut sys = increment_score.into_system();
    sys.initialize(&mut world);
    sys.run(&mut world);

    assert_eq!(world.resource::<Score>().points, 10);
}

#[test]
fn multi_param_system() {
    fn complex_system(mut query: Query<&mut Health, Active>, time: Res<GameTime>) {
        for health in query.iter_mut() {
            assert!(time.dt > 0.0);
            assert_eq!(health.hp, 100);
        }
    }
    let mut world = World::new();
    world.insert_resource(GameTime { dt: 0.016 });
    let e = world.spawn();
    world.insert(e, Health { hp: 100 });

    let mut sys = complex_system.into_system();
    sys.initialize(&mut world);
    sys.run(&mut world);
}

#[test]
fn access_conflict_between_systems() {
    fn writer(_query: Query<&mut Position, Active>) {}
    fn reader(_query: Query<&Position, Active>) {}

    let mut sys_a = writer.into_system();
    let mut sys_b = reader.into_system();

    let mut world = World::new();
    sys_a.initialize(&mut world);
    sys_b.initialize(&mut world);

    assert!(sys_a.access().conflicts_with(sys_b.access()));
}

#[test]
fn no_conflict_different_components() {
    fn sys_a(_q: Query<&mut Position, Active>) {}
    fn sys_b(_q: Query<&mut Velocity, Active>) {}

    let mut a = sys_a.into_system();
    let mut b = sys_b.into_system();

    let mut world = World::new();
    a.initialize(&mut world);
    b.initialize(&mut world);

    assert!(!a.access().conflicts_with(b.access()));
}

#[test]
fn changed_filter_declares_component_read_access() {
    fn reader(_query: Query<Entity, Active, Changed<Health>>) {}
    fn writer(_query: Query<&mut Health, Active>) {}

    let mut read_sys = reader.into_system();
    let mut write_sys = writer.into_system();
    let mut world = World::new();
    read_sys.initialize(&mut world);
    write_sys.initialize(&mut world);

    assert!(
        read_sys.access().conflicts_with(write_sys.access()),
        "Changed<Health> must conflict with Health writers that update change state"
    );
}

#[test]
fn added_filter_declares_component_read_access() {
    fn reader(_query: Query<Entity, Active, Added<Health>>) {}
    fn writer(_query: Query<&mut Health, Active>) {}

    let mut read_sys = reader.into_system();
    let mut write_sys = writer.into_system();
    let mut world = World::new();
    read_sys.initialize(&mut world);
    write_sys.initialize(&mut world);

    assert!(
        read_sys.access().conflicts_with(write_sys.access()),
        "Added<Health> must conflict with Health writers touching change-state storage"
    );
}

#[test]
fn mutable_query_can_use_added_filter_on_same_component() {
    fn mutate_added(mut query: Query<&mut Health, Active, Added<Health>>) {
        for health in query.iter_mut() {
            health.hp += 1;
        }
    }

    let mut world = World::new();
    let mut sys = mutate_added.into_system();
    sys.initialize(&mut world);

    let e = world.spawn();
    world.insert(e, Health { hp: 10 });

    sys.run(&mut world);

    assert_eq!(world.get::<Health>(e).as_deref(), Some(&Health { hp: 11 }));
}

#[test]
fn system_has_name() {
    fn my_named_system() {}
    let sys = my_named_system.into_system();
    assert!(sys.name().contains("my_named_system"));
}

#[test]
#[should_panic(expected = "conflict")]
fn intra_system_param_conflict_detected() {
    fn bad(_a: ResMut<Score>, _b: ResMut<Score>) {}
    let mut world = World::new();
    world.insert_resource(Score { points: 0 });
    let mut sys = bad.into_system();
    sys.initialize(&mut world);
}
