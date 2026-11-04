#![cfg(feature = "dimension-3d")]

#[path = "support/outcomes.rs"]
mod outcomes;
use acacia_core::Entity;
use acacia_ecs::{World, transform3d::LocalTransform3D};
use acacia_tween::{
    TweenClip, TweenClock, TweenOutcome, TweenSequence, TweenSettings, TweenTarget,
    TweenUpdatePhase, runtime,
};
use glam::Vec3;
use outcomes::reported_outcome;

fn setup() -> (World, Entity, Entity) {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    let a = world.spawn();
    let b = world.spawn();
    world.add_component(a, LocalTransform3D::identity());
    world.add_component(b, LocalTransform3D::identity());
    (world, a, b)
}
fn movement(entity: Entity, x: f32) -> TweenClip {
    TweenClip::to(
        TweenTarget::local_position_3d(entity).unwrap(),
        Vec3::X * x,
        1.0,
        TweenSettings::default(),
    )
    .unwrap()
}
fn x(world: &World, entity: Entity) -> f32 {
    world
        .get_component::<LocalTransform3D>(entity)
        .unwrap()
        .position
        .x
}
fn tick(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
    assert!(runtime::dispatch(world).is_empty());
}

#[test]
fn facade_children_are_inert_until_play_and_intervals_consume_time_once() {
    let (mut world, a, b) = setup();
    let mut sequence = TweenSequence::create();
    sequence
        .append(movement(a, 10.0))
        .unwrap()
        .append_interval(0.5)
        .unwrap()
        .append_interval(0.5)
        .unwrap()
        .append(movement(b, 20.0))
        .unwrap();
    tick(&mut world, 1.0);
    assert_eq!((x(&world, a), x(&world, b)), (0.0, 0.0));
    let handle = sequence.play(&mut world).unwrap();
    tick(&mut world, 0.5);
    assert_eq!((x(&world, a), x(&world, b)), (5.0, 0.0));
    tick(&mut world, 1.0);
    assert_eq!((x(&world, a), x(&world, b)), (10.0, 0.0));
    tick(&mut world, 1.0);
    assert_eq!(x(&world, b), 10.0);
    assert!(handle.is_active(&world));
    tick(&mut world, 0.5);
    assert_eq!(x(&world, b), 20.0);
    assert!(!handle.is_active(&world));
}

#[test]
fn facade_nesting_replay_and_disposal_reuse_the_common_handle() {
    let (mut world, a, b) = setup();
    let mut inner = TweenSequence::create();
    inner
        .append(movement(a, 10.0))
        .unwrap()
        .join(movement(b, 20.0))
        .unwrap();
    let mut sequence = TweenSequence::create();
    sequence.insert(0.5, inner.to_clip().unwrap()).unwrap();
    let handle = sequence.play(&mut world).unwrap();
    tick(&mut world, 0.75);
    assert_eq!((x(&world, a), x(&world, b)), (2.5, 5.0));
    assert!(sequence.play(&mut world).is_err());
    sequence.kill(&mut world).unwrap();
    assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::Killed);
    let replay = sequence.play(&mut world).unwrap();
    assert_ne!(handle, replay);
    assert!(sequence.append_interval(1.0).is_err());
    sequence.dispose(&mut world).unwrap();
    assert!(!replay.is_active(&world));
    assert!(sequence.play(&mut world).is_err());
    assert!(sequence.to_clip().is_err());
}
