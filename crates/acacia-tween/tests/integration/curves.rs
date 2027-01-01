use acacia_tween::{Curve, CurveInterpolation as Mode, CurveKey as Key, Ease};

fn key(time: f32, value: f32, tangent: f32) -> Key<f32> {
    Key::hermite(time, value, tangent, tangent)
}

#[test]
fn curves_preserve_nonuniform_key_spacing_tangents_and_ownership() {
    let mut keys = [key(0.0, 0.0, 0.0), key(0.25, 0.0625, 0.5), key(1.0, 1.0, 2.0)];
    let curve = Curve::try_normalized(&keys, Mode::CubicHermite).unwrap();
    keys[1].value = 99.0;
    assert_ne!(keys[1].value, curve.as_keys().unwrap()[1].value);
    for time in [0.0, 0.125, 0.25, 0.5, 0.875, 1.0] {
        assert!((curve.try_evaluate(time).unwrap() - time * time).abs() < 1e-6);
    }
    assert_eq!(curve.try_evaluate(0.5).unwrap(), 0.25);
    assert_eq!(curve.try_evaluate(-1.0).unwrap(), 0.0);
    assert_eq!(curve.try_evaluate(2.0).unwrap(), 1.0);
}

#[test]
fn baking_invokes_user_code_only_during_construction() {
    let mut calls = 0;
    let curve = Curve::bake(
        |t| {
            calls += 1;
            t * t
        },
        5,
    )
    .unwrap();
    assert_eq!(calls, 5);
    assert_eq!(curve.try_evaluate(0.25).unwrap(), 0.0625);
    assert_eq!(curve.try_evaluate(0.375).unwrap(), 0.15625);
    assert_eq!(calls, 5);
}

#[test]
fn malformed_curves_and_nonfinite_extrema_are_rejected() {
    for keys in [
        vec![key(0.0, 0.0, 0.0)],
        vec![key(0.1, 0.0, 0.0), key(1.0, 1.0, 0.0)],
        vec![key(0.0, 0.0, 0.0), key(0.0, 0.5, 0.0), key(1.0, 1.0, 0.0)],
        vec![key(0.0, 0.0, f32::NAN), key(1.0, 1.0, 0.0)],
        vec![key(0.0, f32::MAX, f32::MAX), key(1.0, f32::MAX, -f32::MAX)],
    ] {
        assert!(Curve::try_normalized(&keys, Mode::CubicHermite).is_err());
    }
    assert!(Curve::bake(|_| f32::INFINITY, 2).is_err());
    assert!(Curve::bake(|t| t, 65_537).is_err());
    assert!(Ease::in_back(-1.0).is_err());
    assert!(Ease::out_elastic(1.0, 0.0).is_err());
    assert!(Ease::in_out_elastic(f32::NAN, 1.0).is_err());
}

#[test]
fn parameterized_defaults_match_the_existing_penner_functions() {
    for ease in [
        Ease::in_back(f32::MAX).unwrap(),
        Ease::out_back(f32::MAX).unwrap(),
        Ease::in_out_back(f32::MAX).unwrap(),
    ] {
        assert_eq!(ease.try_evaluate(0.0).unwrap(), 0.0);
        assert_eq!(ease.try_evaluate(1.0).unwrap(), 1.0);
    }
    for (ease, built_in) in [
        (Ease::in_back(1.70158).unwrap(), Ease::InBack),
        (Ease::out_back(1.70158).unwrap(), Ease::OutBack),
        (Ease::in_out_back(1.70158).unwrap(), Ease::InOutBack),
        (Ease::in_elastic(1.0, 0.3).unwrap(), Ease::InElastic),
        (Ease::out_elastic(1.0, 0.3).unwrap(), Ease::OutElastic),
        (Ease::in_out_elastic(1.0, 0.45).unwrap(), Ease::InOutElastic),
    ] {
        for i in 0..=100 {
            let t = i as f32 / 100.0;
            assert!(
                (ease.try_evaluate(t).unwrap() - built_in.evaluate(t)).abs() < 2e-6,
                "{built_in:?} at {t}"
            );
        }
    }
}

#[cfg(feature = "dimension-3d")]
#[test]
fn curve_playback_uses_native_values_and_distinguishes_yoyo_from_rewind() {
    use acacia_core::Vector3;
    use acacia_ecs::{transform3d::Transform3D, world::World};
    use acacia_tween::{TweenClip, TweenClock, TweenCycleMode, TweenSettings, TweenTarget, TweenUpdatePhase, runtime};
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform3D");
    let curve = Curve::bake(|t| t * t, 5).unwrap();
    for (mode, expected) in [(TweenCycleMode::Yoyo, 9.375), (TweenCycleMode::Rewind, 5.625)] {
        let entity = world.spawn();
        world.add_component(entity, Transform3D::identity());
        let clip = TweenClip::to(
            TweenTarget::local_position_3d(entity).unwrap(),
            Vector3::UNIT_X * 10.0,
            1.0,
            TweenSettings {
                curve: Some(curve.clone()),
                repeat: match mode {
                    TweenCycleMode::Yoyo => acacia_tween::TweenRepeat::yoyo(1).unwrap(),
                    TweenCycleMode::Rewind => acacia_tween::TweenRepeat::rewind(1).unwrap(),
                    _ => acacia_tween::TweenRepeat::restart(2).unwrap(),
                },
                ..Default::default()
            },
        )
        .unwrap();
        let handle = acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
        runtime::advance(&mut world, 1.25, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
        assert_eq!(
            world.get_component::<Transform3D>(entity).unwrap().local_position().x,
            expected
        );
        acacia_tween::engine::handle_kill(&handle, &mut world).unwrap();
    }
}
