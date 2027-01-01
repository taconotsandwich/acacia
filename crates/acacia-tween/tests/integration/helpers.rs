use super::outcomes::reported_outcome;
use acacia_core::Vector3;
use acacia_ecs::{World, transform3d::Transform3D};
use acacia_tween::engine::WorldTween;
use acacia_tween::{TweenClip, TweenClock, TweenOutcome, TweenSettings, TweenTarget, TweenUpdatePhase, runtime};

#[test]
fn immediate_helpers_share_values_conflicts_counts_and_root_killing() {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform3D");
    let a = world.spawn();
    let b = world.spawn();
    world.add_component(a, Transform3D::identity());
    world.add_component(b, Transform3D::identity());
    let active = WorldTween::position(&mut world, a, Vector3::UNIT_X * 10.0, 1.0, TweenSettings::default()).unwrap();
    let paused = acacia_tween::engine::clip_play(
        &TweenClip::delay(3.0)
            .unwrap()
            .append(
                TweenClip::to(
                    TweenTarget::local_position_3d(b).unwrap(),
                    Vector3::ONE,
                    1.0,
                    TweenSettings::default(),
                )
                .unwrap(),
            )
            .unwrap(),
        &mut world,
    )
    .unwrap();
    acacia_tween::engine::handle_pause(&paused, &mut world).unwrap();
    let scale = WorldTween::uniform_scale(&mut world, b, 2.0, 1.0, TweenSettings::default()).unwrap();
    assert_eq!(WorldTween::active_count(&world), 3);
    runtime::advance(&mut world, 0.5, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    assert_eq!(world.get_component::<Transform3D>(a).unwrap().local_position().x, 5.0);
    assert_eq!(
        world.get_component::<Transform3D>(b).unwrap().local_scale(),
        Vector3::splat(1.5)
    );
    assert_eq!(
        world.get_component::<Transform3D>(b).unwrap().local_position(),
        Vector3::ZERO
    );
    WorldTween::kill_all(&mut world, b);
    assert_eq!(WorldTween::active_count(&world), 1);
    assert_eq!(reported_outcome(&mut world, &paused), TweenOutcome::Killed);
    assert_eq!(reported_outcome(&mut world, &scale), TweenOutcome::Killed);
    assert!(acacia_tween::engine::handle_is_active(&active, &world));
    let replacement = acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::local_position_3d(a).unwrap(),
            Vector3::ZERO,
            1.0,
            TweenSettings::default(),
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    runtime::advance(
        &mut world,
        0.,
        acacia_tween::TweenClock::GAME,
        acacia_tween::TweenUpdatePhase::Update,
    )
    .unwrap();
    assert_eq!(reported_outcome(&mut world, &active), TweenOutcome::Replaced);
    WorldTween::kill_all(&mut world, a);
    assert!(!acacia_tween::engine::handle_is_active(&replacement, &world));
    assert_eq!(WorldTween::active_count(&world), 0);
    assert!(runtime::dispatch(&mut world).is_empty());
}
