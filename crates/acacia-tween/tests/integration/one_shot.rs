use acacia_core::{Entity, Quaternion, Vector3};
use acacia_ecs::{World, transform3d::Transform3D};
use acacia_tween::engine::WorldTween;
use acacia_tween::{
    Ease, TweenClip, TweenClock, TweenError, TweenOutcome, TweenPlugin, TweenSettings, TweenTarget, TweenUpdatePhase,
    runtime,
};
use std::sync::{Arc, Mutex};

fn entity(world: &mut World) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, Transform3D::default());
    entity
}

fn pose(world: &World, entity: Entity) -> Transform3D {
    *world.get_component::<Transform3D>(entity).unwrap()
}

fn position(entity: Entity) -> TweenTarget<Vector3> {
    TweenTarget::local_position_3d(entity).unwrap()
}

fn scale(entity: Entity) -> TweenTarget<Vector3> {
    TweenTarget::local_scale_3d(entity).unwrap()
}

fn rotation(entity: Entity) -> TweenTarget<Quaternion> {
    TweenTarget::local_rotation_3d(entity).unwrap()
}

#[test]
fn a_one_shot_sequence_matches_the_clip_built_the_same_way() {
    let eased = TweenSettings {
        ease: Ease::InOutSine,
        ..Default::default()
    };
    for root in [TweenSettings::default(), eased] {
        let mut world = World::new();
        world.register_component::<Transform3D>("Transform");
        let (shot, clip) = (entity(&mut world), entity(&mut world));
        let spin = Quaternion::create_from_axis_angle(Vector3::UNIT_Z, 1.);
        let played = acacia_tween::engine::clip_play(
            &TweenClip::to(position(clip), Vector3::UNIT_X, 1., Default::default())
                .unwrap()
                .join(TweenClip::to(scale(clip), Vector3::splat(2.), 2., Default::default()).unwrap())
                .unwrap()
                .append(TweenClip::delay(0.5).unwrap())
                .unwrap()
                .append(TweenClip::to(rotation(clip), spin, 1., Default::default()).unwrap())
                .unwrap()
                .with(root.clone())
                .unwrap(),
            &mut world,
        )
        .unwrap();
        let one_shot = WorldTween::sequence(&mut world)
            .unwrap()
            .append(position(shot), Vector3::UNIT_X, 1., Default::default())
            .unwrap()
            .join(scale(shot), Vector3::splat(2.), 2., Default::default())
            .unwrap()
            .append_delay(0.5)
            .unwrap()
            .append(rotation(shot), spin, 1., Default::default())
            .unwrap()
            .with(root)
            .unwrap()
            .play()
            .unwrap();
        assert_eq!(
            acacia_tween::engine::handle_get_snapshot(&one_shot, &world)
                .unwrap()
                .duration,
            acacia_tween::engine::handle_get_snapshot(&played, &world)
                .unwrap()
                .duration
        );
        for _ in 0..240 {
            runtime::advance(&mut world, 1. / 60., TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
            assert_eq!(pose(&world, shot), pose(&world, clip));
            assert_eq!(
                acacia_tween::engine::handle_is_active(&one_shot, &world),
                acacia_tween::engine::handle_is_active(&played, &world)
            );
        }
        assert!(!acacia_tween::engine::handle_is_active(&one_shot, &world));
        assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
    }
}

#[test]
fn a_one_shot_sequence_reports_termination_and_releases_its_targets() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    let target = entity(&mut world);
    let handle = WorldTween::sequence(&mut world)
        .unwrap()
        .append(position(target), Vector3::UNIT_X, 1., Default::default())
        .unwrap()
        .play()
        .unwrap();
    let outcomes = Arc::new(Mutex::new(Vec::new()));
    let reported = outcomes.clone();
    acacia_tween::engine::handle_on_terminated(&handle, &mut world, move |_, result| {
        reported.lock().unwrap().push(result.outcome);
    })
    .unwrap();
    acacia_tween::engine::handle_kill(&handle, &mut world).unwrap();
    assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
    assert_eq!(*outcomes.lock().unwrap(), [TweenOutcome::Killed]);
    let statistics = TweenPlugin::get_statistics(&world);
    assert_eq!(statistics.live_sequences, 0);
    assert_eq!(statistics.reserved_callbacks, 0);
}

#[test]
fn a_one_shot_sequence_rejects_what_a_clip_rejects() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    let target = entity(&mut world);
    assert_eq!(
        WorldTween::sequence(&mut world)
            .unwrap()
            .append(position(target), Vector3::splat(f32::NAN), 1., Default::default())
            .err(),
        Some(TweenError::InvalidValue)
    );
    assert_eq!(
        WorldTween::sequence(&mut world).unwrap().append_delay(f64::NAN).err(),
        Some(TweenError::InvalidTime)
    );
}

#[test]
fn a_one_shot_sequence_rejects_a_missing_target_when_it_is_added() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    let bare = world.spawn();
    assert_eq!(
        WorldTween::sequence(&mut world)
            .unwrap()
            .append(position(bare), Vector3::UNIT_X, 1., Default::default())
            .err(),
        Some(TweenError::MissingBinding)
    );
    assert_eq!(TweenPlugin::get_statistics(&world).live_sequences, 0);
}

#[test]
fn a_dropped_one_shot_sequence_leaves_later_ones_working() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    let target = entity(&mut world);
    let finished = WorldTween::sequence(&mut world)
        .unwrap()
        .append(position(target), Vector3::UNIT_X, 1., Default::default())
        .unwrap()
        .play()
        .unwrap();
    acacia_tween::engine::handle_kill(&finished, &mut world).unwrap();
    drop(
        WorldTween::sequence(&mut world)
            .unwrap()
            .append(position(target), Vector3::UNIT_Y, 1., Default::default())
            .unwrap(),
    );
    let handle = WorldTween::sequence(&mut world)
        .unwrap()
        .append(position(target), Vector3::UNIT_Z, 1., Default::default())
        .unwrap()
        .append(scale(target), Vector3::ONE, 1., Default::default())
        .unwrap()
        .play()
        .unwrap();
    runtime::advance(&mut world, 1., TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    assert_eq!(pose(&world, target).local_position(), Vector3::UNIT_Z);
    assert!(acacia_tween::engine::handle_is_active(&handle, &world));
    assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
}
