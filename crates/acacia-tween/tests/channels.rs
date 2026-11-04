#![cfg(feature = "dimension-3d")]

use acacia_ecs::{World, hierarchy::Parent, transform3d::LocalTransform3D};
use acacia_tween::{
    TweenAxis, TweenBindings, TweenClip, TweenClock, TweenOutcome, TweenSettings, TweenTarget,
    TweenUpdatePhase, runtime,
};
use glam::{Quat, Vec3};

fn world() -> World {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.register_component::<Parent>("Parent");
    world
}
fn tick(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
}

#[cfg(feature = "dimension-2d")]
#[test]
fn two_dimensional_channels_keep_the_other_axis_and_support_uniform_scale() {
    use acacia_ecs::transform2d::LocalTransform2D;
    use glam::Vec2;
    let mut world = world();
    world.register_component::<LocalTransform2D>("LocalTransform2D");
    let entity = world.spawn();
    world.add_component(entity, LocalTransform2D::identity());
    TweenClip::to(
        TweenTarget::axis(
            TweenTarget::local_position_2d(entity).unwrap(),
            TweenAxis::Y,
        )
        .unwrap(),
        6.0,
        1.0,
        TweenSettings::default(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    TweenClip::to(
        TweenTarget::uniform_scale_2d(entity).unwrap(),
        3.0,
        1.0,
        TweenSettings::default(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    tick(&mut world, 0.5);
    let transform = world.get_component::<LocalTransform2D>(entity).unwrap();
    assert_eq!(transform.position, Vec2::new(0.0, 3.0));
    assert_eq!(transform.scale, Vec2::splat(2.0));
}

#[test]
fn disjoint_axes_coexist_but_whole_scale_replaces_every_overlapping_axis() {
    let mut world = world();
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    let source = TweenTarget::local_scale_3d(entity).unwrap();
    let x = TweenClip::to(
        TweenTarget::axis(source.clone(), TweenAxis::X).unwrap(),
        3.0,
        1.0,
        TweenSettings::default(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    let y = TweenClip::to(
        TweenTarget::axis(source, TweenAxis::Y).unwrap(),
        5.0,
        1.0,
        TweenSettings::default(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    tick(&mut world, 0.5);
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(entity)
            .unwrap()
            .scale,
        Vec3::new(2.0, 3.0, 1.0)
    );
    assert!(x.is_active(&world) && y.is_active(&world));
    let uniform = TweenClip::to(
        TweenTarget::uniform_scale_3d(entity).unwrap(),
        4.0,
        1.0,
        TweenSettings::default(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    tick(&mut world, 0.);
    assert_eq!(
        x.get_snapshot(&world).unwrap().result.unwrap().outcome,
        TweenOutcome::Replaced
    );
    assert_eq!(
        y.get_snapshot(&world).unwrap().result.unwrap().outcome,
        TweenOutcome::Replaced
    );
    tick(&mut world, 0.5);
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(entity)
            .unwrap()
            .scale,
        Vec3::splat(3.0)
    );
    uniform.complete(&mut world).unwrap();
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(entity)
            .unwrap()
            .scale,
        Vec3::splat(4.0)
    );
}

#[test]
fn named_vector_axes_resolve_before_playback_and_reject_invalid_dimensions() {
    let mut world = world();
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    let target = TweenTarget::axis(
        TweenTarget::<Vec3>::named("position").unwrap(),
        TweenAxis::Z,
    )
    .unwrap();
    let mut bindings = TweenBindings::new();
    bindings
        .bind_target("position", TweenTarget::local_position_3d(entity).unwrap())
        .unwrap();
    TweenClip::to(target, 8.0, 1.0, TweenSettings::default())
        .unwrap()
        .play_with(&mut world, &bindings)
        .unwrap();
    tick(&mut world, 0.5);
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(entity)
            .unwrap()
            .position,
        Vec3::new(0.0, 0.0, 4.0)
    );
    assert!(
        TweenTarget::axis(
            TweenTarget::<glam::Vec2>::named("two").unwrap(),
            TweenAxis::Z
        )
        .is_err()
    );
}

#[test]
fn world_axes_preserve_each_other_and_conflict_with_affected_local_fields() {
    let mut world = world();
    let parent = world.spawn();
    let child = world.spawn();
    let mut pose = LocalTransform3D::identity();
    pose.rotation = Quat::from_rotation_z(core::f32::consts::FRAC_PI_2);
    world.add_component(parent, pose);
    world.add_component(child, LocalTransform3D::identity());
    world.add_component(child, Parent(parent));
    let source = TweenTarget::world_position_3d(child).unwrap();
    let x = TweenClip::to(
        TweenTarget::axis(source.clone(), TweenAxis::X).unwrap(),
        10.0,
        1.0,
        TweenSettings::default(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    let y = TweenClip::to(
        TweenTarget::axis(source, TweenAxis::Y).unwrap(),
        20.0,
        1.0,
        TweenSettings::default(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    tick(&mut world, 0.5);
    let local = world
        .get_component::<LocalTransform3D>(child)
        .unwrap()
        .position;
    assert!(
        (local - Vec3::new(10.0, -5.0, 0.0)).length() < 1e-4,
        "{local:?}"
    );
    assert!(x.is_active(&world) && y.is_active(&world));
    TweenClip::to(
        TweenTarget::axis(TweenTarget::local_position_3d(child).unwrap(), TweenAxis::Y).unwrap(),
        1.0,
        1.0,
        TweenSettings::default(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    tick(&mut world, 0.);
    assert!(!x.is_active(&world) && !y.is_active(&world));
}
