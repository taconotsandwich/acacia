use acacia_core::engine::EntityBits;
use acacia_core::{Entity, Quaternion, Vector3};
use acacia_ecs::{World, transform3d::Transform3D};
use acacia_tween::engine::WorldTween;
use acacia_tween::{TweenClip, TweenClock, TweenError, TweenSettings, TweenTarget, TweenUpdatePhase, runtime};

fn setup() -> (World, Entity) {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    let entity = world.spawn();
    world.add_component(entity, Transform3D::default());
    (world, entity)
}

fn tick(world: &mut World, seconds: f64) {
    runtime::advance(world, seconds, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
}

fn pose(world: &World, entity: Entity) -> Transform3D {
    *world.get_component::<Transform3D>(entity).unwrap()
}

#[test]
fn every_way_to_start_a_local_transform_tween_animates_alike() {
    let (mut world, by_name) = setup();
    let (by_target, by_clip, by_from) = {
        let mut spawn = || {
            let entity = world.spawn();
            world.add_component(entity, Transform3D::default());
            entity
        };
        (spawn(), spawn(), spawn())
    };
    let settings = TweenSettings::default;
    WorldTween::position(&mut world, by_name, Vector3::UNIT_X, 1., settings()).unwrap();
    WorldTween::to(
        &mut world,
        TweenTarget::local_position_3d(by_target).unwrap(),
        Vector3::UNIT_X,
        1.,
        settings(),
    )
    .unwrap();
    acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::local_position_3d(by_clip).unwrap(),
            Vector3::UNIT_X,
            1.,
            settings(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    WorldTween::from_to(
        &mut world,
        TweenTarget::local_position_3d(by_from).unwrap(),
        Vector3::ZERO,
        Vector3::UNIT_X,
        1.,
        settings(),
    )
    .unwrap();
    for _ in 0..4 {
        tick(&mut world, 0.3);
        let expected = pose(&world, by_clip);
        assert_eq!(pose(&world, by_name), expected);
        assert_eq!(pose(&world, by_target), expected);
        assert_eq!(pose(&world, by_from), expected);
    }
    assert_eq!(pose(&world, by_name).local_position(), Vector3::UNIT_X);
}

#[test]
fn a_direct_start_refuses_what_a_clip_refuses() {
    let (mut world, entity) = setup();
    let settings = TweenSettings::default;
    assert_eq!(
        WorldTween::position(&mut world, entity, Vector3::splat(f32::NAN), 1., settings()).err(),
        Some(TweenError::InvalidValue)
    );
    assert_eq!(
        WorldTween::position(&mut world, entity, Vector3::UNIT_X, f64::NAN, settings()).err(),
        Some(TweenError::InvalidTime)
    );
    assert_eq!(
        WorldTween::position(&mut world, Entity::PLACEHOLDER, Vector3::UNIT_X, 1., settings()).err(),
        Some(TweenError::MissingBinding)
    );
    let dead = world.spawn();
    world.despawn(dead);
    assert_eq!(
        WorldTween::position(&mut world, dead, Vector3::UNIT_X, 1., settings()).err(),
        Some(TweenError::MissingBinding)
    );
    let bare = world.spawn();
    assert_eq!(
        WorldTween::rotation(&mut world, bare, Quaternion::IDENTITY, 1., settings()).err(),
        Some(TweenError::MissingBinding)
    );
}

#[test]
fn a_direct_start_refuses_a_transform_already_holding_a_bad_value() {
    let (mut world, entity) = setup();
    let settings = TweenSettings::default;
    world
        .get_component_mut::<Transform3D>(entity)
        .unwrap()
        .set_local_position(Vector3::splat(f32::NAN));
    assert_eq!(
        WorldTween::position(&mut world, entity, Vector3::UNIT_X, 1., settings()).err(),
        Some(TweenError::MissingBinding)
    );
    world
        .get_component_mut::<Transform3D>(entity)
        .unwrap()
        .set_local_rotation(Quaternion::new(0., 0., 0., 0.));
    assert_eq!(
        WorldTween::rotation(&mut world, entity, Quaternion::IDENTITY, 1., settings()).err(),
        Some(TweenError::MissingBinding)
    );
    // A nonzero rotation too small to square is still one a tween can normalize.
    world
        .get_component_mut::<Transform3D>(entity)
        .unwrap()
        .set_local_rotation(Quaternion::new(0., 0., 0., 1e-30));
    assert!(WorldTween::rotation(&mut world, entity, Quaternion::IDENTITY, 1., settings()).is_ok());
}
