use super::outcomes::reported_outcome;
use acacia_core::Vector3;
use acacia_core::engine::ToGlam;
use acacia_ecs::{World, transform3d::Transform3D};
use acacia_tween::{
    Curve, CurveInterpolation, CurveKey, TweenClip, TweenClock, TweenEffects, TweenOutcome, TweenPunchSettings,
    TweenSettings, TweenShakeSettings, TweenTarget, TweenUpdatePhase, runtime,
};

fn world() -> (World, acacia_core::Entity) {
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    let e = world.spawn();
    world.add_component(e, Transform3D::identity().with_local_position(Vector3::UNIT_X));
    (world, e)
}
fn value(world: &World, e: acacia_core::Entity) -> Vector3 {
    world.get_component::<Transform3D>(e).unwrap().local_position()
}
fn advance(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
}

#[test]
fn punch_captures_at_activation_and_returns_to_that_baseline() {
    let (mut world, e) = world();
    let target = TweenTarget::local_position_3d(e).unwrap();
    let punch = TweenEffects::punch(
        target.clone(),
        Vector3::UNIT_X * 2.,
        1.,
        TweenPunchSettings {
            frequency: 1.,
            damping: 0.,
        },
    )
    .unwrap();
    let clip = TweenClip::to(target, Vector3::UNIT_X * 10., 1., TweenSettings::default())
        .unwrap()
        .append(punch)
        .unwrap();
    assert_eq!(value(&world, e).x, 1.);
    let handle = acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
    advance(&mut world, 1.25);
    assert_eq!(value(&world, e).x, 11.5);
    acacia_tween::engine::handle_complete(&handle, &mut world).unwrap();
    assert_eq!(value(&world, e).x, 10.);
    assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::Completed);
}

fn shake(steps: &[f64], seed: u32) -> Vector3 {
    let (mut world, e) = world();
    let clip = TweenEffects::shake(
        TweenTarget::local_position_3d(e).unwrap(),
        Vector3::splat(3.),
        1.,
        TweenShakeSettings {
            frequency: 8.,
            damping: 0.5,
            seed,
        },
    )
    .unwrap();
    let handle = acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
    for &step in steps {
        advance(&mut world, step);
    }
    let sampled = value(&world, e);
    acacia_tween::engine::handle_seek(&handle, &mut world, 0.125).unwrap();
    acacia_tween::engine::handle_seek(&handle, &mut world, 0.375).unwrap();
    assert!(value(&world, e).to_glam().abs_diff_eq(sampled.to_glam(), 1e-6));
    acacia_tween::engine::handle_complete(&handle, &mut world).unwrap();
    assert_eq!(value(&world, e), Vector3::UNIT_X);
    sampled
}

#[test]
fn seeded_shake_depends_on_playhead_instead_of_frame_partition_or_seek_history() {
    let value = shake(&[0.375], 123);
    assert_eq!(value, shake(&[0.125; 3], 123));
    assert_ne!(value, shake(&[0.375], 456));
    assert!((value - Vector3::UNIT_X).abs().to_glam().max_element() <= 3.);
}

#[test]
fn custom_ease_endpoints_cannot_prevent_effect_baseline_restoration() {
    let (mut world, e) = world();
    let curve = Curve::try_normalized(
        &[CurveKey::new(0., 0.), CurveKey::new(1., 0.25)],
        CurveInterpolation::Linear,
    )
    .unwrap();
    let handle = acacia_tween::engine::clip_play(
        &TweenEffects::punch(
            TweenTarget::local_position_3d(e).unwrap(),
            Vector3::UNIT_X * 4.,
            1.,
            TweenPunchSettings {
                frequency: 1.,
                damping: 0.,
            },
        )
        .unwrap()
        .with(TweenSettings {
            curve: Some(curve),
            ..Default::default()
        })
        .unwrap(),
        &mut world,
    )
    .unwrap();
    advance(&mut world, 0.5);
    assert!(value(&world, e).x > 1.);
    advance(&mut world, 0.5);
    assert_eq!(value(&world, e), Vector3::UNIT_X);
    assert!(!acacia_tween::engine::handle_is_active(&handle, &world));
}

#[test]
fn effects_reject_invalid_parameters_before_playback() {
    let (_, e) = world();
    let target = TweenTarget::local_position_3d(e).unwrap();
    for (frequency, damping) in [(0., 0.), (-1., 0.), (f32::NAN, 0.), (1., -1.), (1., f32::INFINITY)] {
        assert!(
            TweenEffects::punch(
                target.clone(),
                Vector3::ONE,
                1.,
                TweenPunchSettings { frequency, damping }
            )
            .is_err()
        );
    }
    assert!(
        TweenEffects::shake(
            target,
            Vector3::ONE,
            f64::MAX,
            TweenShakeSettings {
                frequency: f32::MAX,
                damping: 1.,
                seed: 1
            }
        )
        .is_err()
    );
}
