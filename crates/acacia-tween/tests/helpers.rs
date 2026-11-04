#![cfg(feature = "dimension-3d")]

use acacia_ecs::{World, transform3d::LocalTransform3D};
use acacia_tween::{
    Tween, TweenClip, TweenClock, TweenOutcome, TweenSettings, TweenTarget, TweenUpdatePhase,
    runtime,
};
use glam::Vec3;

#[test]
fn immediate_helpers_share_values_conflicts_counts_and_root_killing() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    let a = world.spawn();
    let b = world.spawn();
    world.add_component(a, LocalTransform3D::identity());
    world.add_component(b, LocalTransform3D::identity());
    let active =
        Tween::position(&mut world, a, Vec3::X * 10.0, 1.0, TweenSettings::default()).unwrap();
    let paused = TweenClip::delay(3.0)
        .unwrap()
        .append(
            TweenClip::to(
                TweenTarget::local_position_3d(b).unwrap(),
                Vec3::ONE,
                1.0,
                TweenSettings::default(),
            )
            .unwrap(),
        )
        .unwrap()
        .play(&mut world)
        .unwrap();
    paused.pause(&mut world).unwrap();
    let scale = Tween::uniform_scale(&mut world, b, 2.0, 1.0, TweenSettings::default()).unwrap();
    assert_eq!(Tween::active_count(&world), 3);
    runtime::advance(
        &mut world,
        0.5,
        TweenClock::Scaled,
        TweenUpdatePhase::Update,
    )
    .unwrap();
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(a)
            .unwrap()
            .position
            .x,
        5.0
    );
    assert_eq!(
        world.get_component::<LocalTransform3D>(b).unwrap().scale,
        Vec3::splat(1.5)
    );
    assert_eq!(
        world.get_component::<LocalTransform3D>(b).unwrap().position,
        Vec3::ZERO
    );
    Tween::kill_all(&mut world, b);
    assert_eq!(Tween::active_count(&world), 1);
    assert_eq!(
        paused.get_snapshot(&world).unwrap().result.unwrap().outcome,
        TweenOutcome::Killed
    );
    assert_eq!(
        scale.get_snapshot(&world).unwrap().result.unwrap().outcome,
        TweenOutcome::Killed
    );
    assert!(active.is_active(&world));
    let replacement = TweenClip::to(
        TweenTarget::local_position_3d(a).unwrap(),
        Vec3::ZERO,
        1.0,
        TweenSettings::default(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    runtime::advance(
        &mut world,
        0.,
        acacia_tween::TweenClock::Scaled,
        acacia_tween::TweenUpdatePhase::Update,
    )
    .unwrap();
    assert_eq!(
        active.get_snapshot(&world).unwrap().result.unwrap().outcome,
        TweenOutcome::Replaced
    );
    Tween::kill_all(&mut world, a);
    assert!(!replacement.is_active(&world));
    assert_eq!(Tween::active_count(&world), 0);
    assert!(runtime::dispatch(&mut world).is_empty());
}
