#![cfg(feature = "dimension-3d")]

use acacia_core::Entity;
use acacia_ecs::{World, transform3d::LocalTransform3D};
use acacia_tween::{
    TweenClip, TweenClock, TweenRepeat, TweenSettings, TweenTarget, TweenUpdatePhase, runtime,
};
use glam::{Quat, Vec3};

fn setup() -> (World, Entity) {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::default());
    (world, entity)
}
fn move_to(entity: Entity, to: f32) -> TweenClip {
    TweenClip::to(
        TweenTarget::local_position_3d(entity).unwrap(),
        Vec3::X * to,
        1.,
        Default::default(),
    )
    .unwrap()
}
fn repeat(count: u32) -> TweenSettings {
    TweenSettings {
        repeat: TweenRepeat::incremental(count).unwrap(),
        ..Default::default()
    }
}
fn tick(world: &mut World, dt: f64) {
    runtime::advance(world, dt, TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
}
fn x(world: &World, entity: Entity) -> f32 {
    world
        .get_component::<LocalTransform3D>(entity)
        .unwrap()
        .position
        .x
}

#[test]
fn sequential_absolute_values_repeat_by_the_groups_net_displacement() {
    for deltas in [vec![4.5], vec![0.25; 18]] {
        let (mut world, entity) = setup();
        let clip = move_to(entity, 10.)
            .append(move_to(entity, 20.))
            .unwrap()
            .with(repeat(3))
            .unwrap();
        let handle = clip.play(&mut world).unwrap();
        for delta in deltas {
            tick(&mut world, delta);
        }
        assert_eq!(x(&world, entity), 45.);
        assert_eq!(handle.get_snapshot(&world).unwrap().completed_cycles, 2);
        handle.seek(&mut world, 0.5).unwrap();
        assert_eq!(x(&world, entity), 5.);
        handle.seek(&mut world, 4.5).unwrap();
        assert_eq!(x(&world, entity), 45.);
        handle.complete(&mut world).unwrap();
        assert_eq!(x(&world, entity), 60.);
    }
}

#[test]
fn nested_incremental_groups_keep_their_distinct_displacements() {
    let (mut world, entity) = setup();
    let inner = TweenClip::sequence()
        .append(move_to(entity, 10.))
        .unwrap()
        .with(repeat(2))
        .unwrap();
    let clip = TweenClip::sequence()
        .append(inner)
        .unwrap()
        .with(repeat(3))
        .unwrap();
    let handle = clip.play(&mut world).unwrap();
    tick(&mut world, 3.5);
    assert_eq!(x(&world, entity), 35.);
    for (time, expected) in [(0.5, 5.), (5.5, 55.), (2.5, 25.), (1.5, 15.)] {
        handle.seek(&mut world, time).unwrap();
        assert_eq!(x(&world, entity), expected);
    }
    handle.complete(&mut world).unwrap();
    assert_eq!(x(&world, entity), 60.);
}

#[test]
fn delayed_children_hold_carried_values_and_joined_targets_keep_separate_offsets() {
    let (mut world, entity) = setup();
    let other = world.spawn();
    world.add_component(other, LocalTransform3D::default());
    let clip = TweenClip::delay(1.)
        .unwrap()
        .append(move_to(entity, 10.))
        .unwrap()
        .join(move_to(other, 30.))
        .unwrap()
        .with(repeat(2))
        .unwrap();
    let handle = clip.play(&mut world).unwrap();
    tick(&mut world, 2.5);
    assert_eq!((x(&world, entity), x(&world, other)), (10., 30.));
    handle.seek(&mut world, 0.5).unwrap();
    assert_eq!((x(&world, entity), x(&world, other)), (0., 0.));
    handle.seek(&mut world, 2.5).unwrap();
    assert_eq!((x(&world, entity), x(&world, other)), (10., 30.));
    handle.complete(&mut world).unwrap();
    assert_eq!((x(&world, entity), x(&world, other)), (20., 60.));
}

#[test]
fn incremental_group_uses_actual_final_pose_for_yoyo_and_quaternions() {
    let (mut world, entity) = setup();
    let rotation = TweenClip::to(
        TweenTarget::local_rotation_3d(entity).unwrap(),
        Quat::from_rotation_z(0.5),
        1.,
        Default::default(),
    )
    .unwrap();
    let return_trip = move_to(entity, 10.)
        .with(TweenSettings {
            repeat: TweenRepeat::yoyo(1).unwrap(),
            ..Default::default()
        })
        .unwrap();
    let clip = rotation.join(return_trip).unwrap().with(repeat(3)).unwrap();
    let handle = clip.play(&mut world).unwrap();
    handle.complete(&mut world).unwrap();
    assert_eq!(x(&world, entity), 0.);
    assert!(
        world
            .get_component::<LocalTransform3D>(entity)
            .unwrap()
            .rotation
            .abs_diff_eq(Quat::from_rotation_z(1.5), 1e-5)
    );
}

#[test]
fn zero_duration_group_repeats_finish_in_one_evaluation() {
    let (mut world, entity) = setup();
    let clip = TweenClip::sequence()
        .append(
            TweenClip::from_to(
                TweenTarget::local_position_3d(entity).unwrap(),
                Vec3::ZERO,
                Vec3::X,
                0.,
                Default::default(),
            )
            .unwrap(),
        )
        .unwrap()
        .with(repeat(3))
        .unwrap();
    let handle = clip.play(&mut world).unwrap();
    tick(&mut world, 0.);
    assert_eq!(x(&world, entity), 3.);
    assert!(!handle.is_active(&world));
}

#[test]
fn world_and_local_targets_keep_independent_group_offsets() {
    use acacia_ecs::hierarchy::Parent;
    let (mut world, parent) = setup();
    world.register_component::<Parent>("Parent");
    world
        .get_component_mut::<LocalTransform3D>(parent)
        .unwrap()
        .position
        .x = 4.;
    let child = world.spawn();
    world.add_component(child, Parent(parent));
    world.add_component(
        child,
        LocalTransform3D {
            position: Vec3::X,
            ..Default::default()
        },
    );
    let clip = TweenClip::to(
        TweenTarget::world_position_3d(child).unwrap(),
        Vec3::X * 15.,
        1.,
        Default::default(),
    )
    .unwrap()
    .join(move_to(parent, 14.))
    .unwrap()
    .with(repeat(3))
    .unwrap();
    let handle = clip.play(&mut world).unwrap();
    tick(&mut world, 1.5);
    assert_eq!((x(&world, parent), x(&world, child)), (19., 1.));
    handle.seek(&mut world, 0.5).unwrap();
    assert_eq!((x(&world, parent), x(&world, child)), (9., 1.));
    handle.complete(&mut world).unwrap();
    assert_eq!((x(&world, parent), x(&world, child)), (34., 1.));
}
