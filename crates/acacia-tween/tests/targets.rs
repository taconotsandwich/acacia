#![cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]

use acacia_ecs::{
    World, hierarchy::Parent, transform2d::LocalTransform2D, transform3d::LocalTransform3D,
};
use acacia_tween::{
    TweenClip, TweenClock, TweenConflictPolicy, TweenOutcome, TweenSettings, TweenTarget,
    TweenUpdatePhase, runtime,
};
use glam::{Quat, Vec2, Vec3};

fn tick(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
}

#[test]
fn world_position_tracks_parent_writes_in_the_same_tick_without_propagation() {
    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<LocalTransform3D>("Transform");
    let parent = world.spawn();
    world.add_component(
        parent,
        LocalTransform3D {
            position: Vec3::X * 10.0,
            rotation: Quat::from_rotation_z(core::f32::consts::FRAC_PI_2),
            scale: Vec3::splat(2.0),
        },
    );
    let child = world.spawn();
    world.add_component(child, Parent(parent));
    world.add_component(
        child,
        LocalTransform3D {
            position: Vec3::X,
            ..Default::default()
        },
    );
    TweenClip::to(
        TweenTarget::local_position_3d(parent).unwrap(),
        Vec3::X * 20.0,
        1.0,
        Default::default(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    let handle = TweenClip::to(
        TweenTarget::world_position_3d(child).unwrap(),
        Vec3::new(20.0, 10.0, 0.0),
        1.0,
        Default::default(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    tick(&mut world, 0.5);
    let local = world.get_component::<LocalTransform3D>(child).unwrap();
    assert!(local.position.abs_diff_eq(Vec3::new(3.0, 0.0, 0.0), 1e-5));
    drop(local);
    handle.complete(&mut world).unwrap();
    let parent = world
        .get_component::<LocalTransform3D>(parent)
        .unwrap()
        .to_global();
    let child = world.get_component::<LocalTransform3D>(child).unwrap();
    assert!(
        parent
            .combined_with_local(&child)
            .position
            .abs_diff_eq(Vec3::new(20.0, 10.0, 0.0), 1e-5)
    );
}

#[test]
fn world_2d_rotation_uses_radians_and_scale_converts_through_parent() {
    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<LocalTransform2D>("Transform");
    let parent = world.spawn();
    world.add_component(
        parent,
        LocalTransform2D {
            rotation: 0.5,
            scale: Vec2::splat(2.0),
            ..Default::default()
        },
    );
    let child = world.spawn();
    world.add_component(child, Parent(parent));
    world.add_component(child, LocalTransform2D::identity());
    TweenClip::to(
        TweenTarget::world_rotation_2d(child).unwrap(),
        1.5,
        1.0,
        Default::default(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap()
    .complete(&mut world)
    .unwrap();
    assert!(
        (world
            .get_component::<LocalTransform2D>(child)
            .unwrap()
            .rotation
            - 1.0)
            .abs()
            < 1e-5
    );
    TweenClip::to(
        TweenTarget::world_scale_2d(child).unwrap(),
        Vec2::splat(6.0),
        1.0,
        Default::default(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap()
    .complete(&mut world)
    .unwrap();
    assert!(
        world
            .get_component::<LocalTransform2D>(child)
            .unwrap()
            .scale
            .abs_diff_eq(Vec2::splat(3.0), 1e-5)
    );
}

#[test]
fn local_and_world_targets_share_ownership_independent_of_slot_reuse() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    let first = TweenClip::to(
        TweenTarget::local_position_3d(entity).unwrap(),
        Vec3::ONE,
        1.0,
        Default::default(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    let second = TweenClip::to(
        TweenTarget::world_position_3d(entity).unwrap(),
        Vec3::splat(2.0),
        1.0,
        Default::default(),
    )
    .unwrap();
    let rejected = second
        .with(TweenSettings {
            conflict: TweenConflictPolicy::Reject,
            ..Default::default()
        })
        .unwrap()
        .play(&mut world)
        .unwrap();
    runtime::advance(&mut world, 0., TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
    assert_eq!(
        rejected
            .get_snapshot(&world)
            .unwrap()
            .result
            .unwrap()
            .outcome,
        TweenOutcome::ConflictRejected
    );
    assert!(first.is_active(&world));
    second.play(&mut world).unwrap();
    runtime::advance(&mut world, 0., TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
    assert_eq!(
        first.get_snapshot(&world).unwrap().result.unwrap().outcome,
        TweenOutcome::Replaced
    );
}

#[test]
fn extreme_finite_endpoints_interpolate_without_an_overflowing_difference() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    let handle = TweenClip::from_to(
        TweenTarget::local_position_3d(entity).unwrap(),
        Vec3::splat(-f32::MAX),
        Vec3::splat(f32::MAX),
        1.0,
        Default::default(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    tick(&mut world, 0.5);
    assert!(handle.is_active(&world));
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(entity)
            .unwrap()
            .position,
        Vec3::ZERO
    );
}

#[test]
fn delayed_world_capture_is_partition_invariant_even_when_the_parent_was_created_later() {
    for steps in [vec![0.75], vec![0.25; 3]] {
        let mut world = World::new();
        world.register_component::<Parent>("Parent");
        world.register_component::<LocalTransform3D>("Transform");
        let parent = world.spawn();
        world.add_component(parent, LocalTransform3D::identity());
        let child = world.spawn();
        world.add_component(child, Parent(parent));
        world.add_component(child, LocalTransform3D::identity());
        TweenClip::to(
            TweenTarget::world_position_3d(child).unwrap(),
            Vec3::X * 10.0,
            1.0,
            TweenSettings {
                delay: 0.5,
                ..Default::default()
            },
        )
        .unwrap()
        .play(&mut world)
        .unwrap();
        TweenClip::to(
            TweenTarget::local_position_3d(parent).unwrap(),
            Vec3::X * 10.0,
            1.0,
            Default::default(),
        )
        .unwrap()
        .play(&mut world)
        .unwrap();
        for delta in steps {
            tick(&mut world, delta);
        }
        assert!(
            world
                .get_component::<LocalTransform3D>(child)
                .unwrap()
                .position
                .abs_diff_eq(Vec3::X * -1.25, 1e-5)
        );
    }
}
