use super::outcomes::reported_outcome;
use acacia_core::{Entity, Vector3};
use acacia_ecs::{World, transform3d::Transform3D};
use acacia_tween::{
    TweenClip, TweenClock, TweenOutcome, TweenSequence, TweenSettings, TweenTarget, TweenUpdatePhase, runtime,
};

fn setup() -> (World, Entity, Entity) {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform3D");
    let a = world.spawn();
    let b = world.spawn();
    world.add_component(a, Transform3D::identity());
    world.add_component(b, Transform3D::identity());
    (world, a, b)
}
fn movement(entity: Entity, x: f32) -> TweenClip {
    TweenClip::to(
        TweenTarget::local_position_3d(entity).unwrap(),
        Vector3::UNIT_X * x,
        1.0,
        TweenSettings::default(),
    )
    .unwrap()
}
fn x(world: &World, entity: Entity) -> f32 {
    world.get_component::<Transform3D>(entity).unwrap().local_position().x
}
fn tick(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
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
    let handle = acacia_tween::engine::sequence_play(&mut sequence, &mut world).unwrap();
    tick(&mut world, 0.5);
    assert_eq!((x(&world, a), x(&world, b)), (5.0, 0.0));
    tick(&mut world, 1.0);
    assert_eq!((x(&world, a), x(&world, b)), (10.0, 0.0));
    tick(&mut world, 1.0);
    assert_eq!(x(&world, b), 10.0);
    assert!(acacia_tween::engine::handle_is_active(&handle, &world));
    tick(&mut world, 0.5);
    assert_eq!(x(&world, b), 20.0);
    assert!(!acacia_tween::engine::handle_is_active(&handle, &world));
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
    let handle = acacia_tween::engine::sequence_play(&mut sequence, &mut world).unwrap();
    tick(&mut world, 0.75);
    assert_eq!((x(&world, a), x(&world, b)), (2.5, 5.0));
    assert!(acacia_tween::engine::sequence_play(&mut sequence, &mut world).is_err());
    acacia_tween::engine::sequence_kill(&sequence, &mut world).unwrap();
    assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::Killed);
    let replay = acacia_tween::engine::sequence_play(&mut sequence, &mut world).unwrap();
    assert_ne!(handle, replay);
    assert!(sequence.append_interval(1.0).is_err());
    acacia_tween::engine::sequence_dispose(&mut sequence, &mut world).unwrap();
    assert!(!acacia_tween::engine::handle_is_active(&replay, &world));
    assert!(acacia_tween::engine::sequence_play(&mut sequence, &mut world).is_err());
    assert!(sequence.to_clip().is_err());
}
