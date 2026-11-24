#![cfg(feature = "dimension-3d")]

use acacia_core::Entity;
use acacia_ecs::{World, transform3d::LocalTransform3D};
use acacia_tween::{
    Tween, TweenClip, TweenClock, TweenEase, TweenError, TweenOutcome, TweenPlugin, TweenSettings,
    TweenTarget, TweenUpdatePhase, ease::EaseKind, runtime,
};
use glam::{Quat, Vec3};
use std::sync::{Arc, Mutex};

fn entity(world: &mut World) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::default());
    entity
}

fn pose(world: &World, entity: Entity) -> LocalTransform3D {
    *world.get_component::<LocalTransform3D>(entity).unwrap()
}

fn position(entity: Entity) -> TweenTarget<Vec3> {
    TweenTarget::local_position_3d(entity).unwrap()
}

fn scale(entity: Entity) -> TweenTarget<Vec3> {
    TweenTarget::local_scale_3d(entity).unwrap()
}

fn rotation(entity: Entity) -> TweenTarget<Quat> {
    TweenTarget::local_rotation_3d(entity).unwrap()
}

#[test]
fn a_one_shot_sequence_matches_the_clip_built_the_same_way() {
    let eased = TweenSettings {
        ease: TweenEase::built_in(EaseKind::InOutSine),
        ..Default::default()
    };
    for root in [TweenSettings::default(), eased] {
        let mut world = World::new();
        world.register_component::<LocalTransform3D>("Transform");
        let (shot, clip) = (entity(&mut world), entity(&mut world));
        let spin = Quat::from_rotation_z(1.);
        let played = TweenClip::to(position(clip), Vec3::X, 1., Default::default())
            .unwrap()
            .join(TweenClip::to(scale(clip), Vec3::splat(2.), 2., Default::default()).unwrap())
            .unwrap()
            .append(TweenClip::delay(0.5).unwrap())
            .unwrap()
            .append(TweenClip::to(rotation(clip), spin, 1., Default::default()).unwrap())
            .unwrap()
            .with(root.clone())
            .unwrap()
            .play(&mut world)
            .unwrap();
        let one_shot = Tween::sequence(&mut world)
            .unwrap()
            .append(position(shot), Vec3::X, 1., Default::default())
            .unwrap()
            .join(scale(shot), Vec3::splat(2.), 2., Default::default())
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
            one_shot.get_snapshot(&world).unwrap().duration,
            played.get_snapshot(&world).unwrap().duration
        );
        for _ in 0..240 {
            runtime::advance(
                &mut world,
                1. / 60.,
                TweenClock::Scaled,
                TweenUpdatePhase::Update,
            )
            .unwrap();
            assert_eq!(pose(&world, shot), pose(&world, clip));
            assert_eq!(one_shot.is_active(&world), played.is_active(&world));
        }
        assert!(!one_shot.is_active(&world));
        assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
    }
}

#[test]
fn a_one_shot_sequence_reports_termination_and_releases_its_targets() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    let target = entity(&mut world);
    let handle = Tween::sequence(&mut world)
        .unwrap()
        .append(position(target), Vec3::X, 1., Default::default())
        .unwrap()
        .play()
        .unwrap();
    let outcomes = Arc::new(Mutex::new(Vec::new()));
    let reported = outcomes.clone();
    handle
        .on_terminated(&mut world, move |_, result| {
            reported.lock().unwrap().push(result.outcome);
        })
        .unwrap();
    handle.kill(&mut world).unwrap();
    assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
    assert_eq!(*outcomes.lock().unwrap(), [TweenOutcome::Killed]);
    let statistics = TweenPlugin::get_statistics(&world);
    assert_eq!(statistics.live_sequences, 0);
    assert_eq!(statistics.reserved_callbacks, 0);
}

#[test]
fn a_one_shot_sequence_rejects_what_a_clip_rejects() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    let target = entity(&mut world);
    assert_eq!(
        Tween::sequence(&mut world)
            .unwrap()
            .append(position(target), Vec3::NAN, 1., Default::default())
            .err(),
        Some(TweenError::InvalidValue)
    );
    assert_eq!(
        Tween::sequence(&mut world)
            .unwrap()
            .append_delay(f64::NAN)
            .err(),
        Some(TweenError::InvalidTime)
    );
}

#[test]
fn a_one_shot_sequence_rejects_a_missing_target_when_it_is_added() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    let bare = world.spawn();
    assert_eq!(
        Tween::sequence(&mut world)
            .unwrap()
            .append(position(bare), Vec3::X, 1., Default::default())
            .err(),
        Some(TweenError::MissingBinding)
    );
    assert_eq!(TweenPlugin::get_statistics(&world).live_sequences, 0);
}

#[test]
fn a_dropped_one_shot_sequence_leaves_later_ones_working() {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    let target = entity(&mut world);
    let finished = Tween::sequence(&mut world)
        .unwrap()
        .append(position(target), Vec3::X, 1., Default::default())
        .unwrap()
        .play()
        .unwrap();
    finished.kill(&mut world).unwrap();
    drop(
        Tween::sequence(&mut world)
            .unwrap()
            .append(position(target), Vec3::Y, 1., Default::default())
            .unwrap(),
    );
    let handle = Tween::sequence(&mut world)
        .unwrap()
        .append(position(target), Vec3::Z, 1., Default::default())
        .unwrap()
        .append(scale(target), Vec3::ONE, 1., Default::default())
        .unwrap()
        .play()
        .unwrap();
    runtime::advance(&mut world, 1., TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
    assert_eq!(pose(&world, target).position, Vec3::Z);
    assert!(handle.is_active(&world));
    assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
}
