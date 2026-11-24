#![cfg(feature = "dimension-3d")]
#[path = "support/outcomes.rs"]
mod outcomes;
use acacia_ecs::{World, transform3d::LocalTransform3D};
use acacia_tween::{
    TweenClip, TweenClock, TweenCurve, TweenCurveInterpolation, TweenCurveKey, TweenEase,
    TweenEffects, TweenOutcome, TweenPunchSettings, TweenSettings, TweenShakeSettings, TweenTarget,
    TweenUpdatePhase, runtime,
};
use glam::Vec3;
use outcomes::reported_outcome;

fn world() -> (World, acacia_core::Entity) {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    let e = world.spawn();
    world.add_component(
        e,
        LocalTransform3D {
            position: Vec3::X,
            ..Default::default()
        },
    );
    (world, e)
}
fn value(world: &World, e: acacia_core::Entity) -> Vec3 {
    world.get_component::<LocalTransform3D>(e).unwrap().position
}
fn advance(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
}

#[test]
fn punch_captures_at_activation_and_returns_to_that_baseline() {
    let (mut world, e) = world();
    let target = TweenTarget::local_position_3d(e).unwrap();
    let punch = TweenEffects::punch(
        target.clone(),
        Vec3::X * 2.,
        1.,
        TweenPunchSettings {
            frequency: 1.,
            damping: 0.,
        },
    )
    .unwrap();
    let clip = TweenClip::to(target, Vec3::X * 10., 1., TweenSettings::default())
        .unwrap()
        .append(punch)
        .unwrap();
    assert_eq!(value(&world, e).x, 1.);
    let handle = clip.play(&mut world).unwrap();
    advance(&mut world, 1.25);
    assert_eq!(value(&world, e).x, 11.5);
    handle.complete(&mut world).unwrap();
    assert_eq!(value(&world, e).x, 10.);
    assert_eq!(
        reported_outcome(&mut world, &handle),
        TweenOutcome::Completed
    );
}

fn shake(steps: &[f64], seed: u32) -> Vec3 {
    let (mut world, e) = world();
    let clip = TweenEffects::shake(
        TweenTarget::local_position_3d(e).unwrap(),
        Vec3::splat(3.),
        1.,
        TweenShakeSettings {
            frequency: 8.,
            damping: 0.5,
            seed,
        },
    )
    .unwrap();
    let handle = clip.play(&mut world).unwrap();
    for &step in steps {
        advance(&mut world, step);
    }
    let sampled = value(&world, e);
    handle.seek(&mut world, 0.125).unwrap();
    handle.seek(&mut world, 0.375).unwrap();
    assert!(value(&world, e).abs_diff_eq(sampled, 1e-6));
    handle.complete(&mut world).unwrap();
    assert_eq!(value(&world, e), Vec3::X);
    sampled
}

#[test]
fn seeded_shake_depends_on_playhead_instead_of_frame_partition_or_seek_history() {
    let value = shake(&[0.375], 123);
    assert_eq!(value, shake(&[0.125; 3], 123));
    assert_ne!(value, shake(&[0.375], 456));
    assert!((value - Vec3::X).abs().max_element() <= 3.);
}

#[test]
fn custom_ease_endpoints_cannot_prevent_effect_baseline_restoration() {
    let (mut world, e) = world();
    let curve = TweenCurve::create(
        &[
            TweenCurveKey {
                time: 0.,
                value: 0.,
                in_tangent: 0.,
                out_tangent: 0.,
            },
            TweenCurveKey {
                time: 1.,
                value: 0.25,
                in_tangent: 0.,
                out_tangent: 0.,
            },
        ],
        TweenCurveInterpolation::Linear,
    )
    .unwrap();
    let handle = TweenEffects::punch(
        TweenTarget::local_position_3d(e).unwrap(),
        Vec3::X * 4.,
        1.,
        TweenPunchSettings {
            frequency: 1.,
            damping: 0.,
        },
    )
    .unwrap()
    .with(TweenSettings {
        ease: TweenEase::curve(curve),
        ..Default::default()
    })
    .unwrap()
    .play(&mut world)
    .unwrap();
    advance(&mut world, 0.5);
    assert!(value(&world, e).x > 1.);
    advance(&mut world, 0.5);
    assert_eq!(value(&world, e), Vec3::X);
    assert!(!handle.is_active(&world));
}

#[test]
fn effects_reject_invalid_parameters_before_playback() {
    let (_, e) = world();
    let target = TweenTarget::local_position_3d(e).unwrap();
    for (frequency, damping) in [
        (0., 0.),
        (-1., 0.),
        (f32::NAN, 0.),
        (1., -1.),
        (1., f32::INFINITY),
    ] {
        assert!(
            TweenEffects::punch(
                target.clone(),
                Vec3::ONE,
                1.,
                TweenPunchSettings { frequency, damping }
            )
            .is_err()
        );
    }
    assert!(
        TweenEffects::shake(
            target,
            Vec3::ONE,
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
