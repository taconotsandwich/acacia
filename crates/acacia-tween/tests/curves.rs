#[cfg(feature = "ffi")]
use acacia_scripting_core::abi::Out;
use acacia_tween::{
    TweenCurve, TweenCurveInterpolation as Mode, TweenCurveKey as Key, TweenEase, ease::EaseKind,
};

fn key(time: f32, value: f32, tangent: f32) -> Key {
    Key {
        time,
        value,
        in_tangent: tangent,
        out_tangent: tangent,
    }
}

#[test]
fn curves_preserve_nonuniform_key_spacing_tangents_and_ownership() {
    let mut keys = [
        key(0.0, 0.0, 0.0),
        key(0.25, 0.0625, 0.5),
        key(1.0, 1.0, 2.0),
    ];
    let curve = TweenCurve::create(&keys, Mode::CubicHermite).unwrap();
    keys[1].value = 99.0;
    assert_ne!(keys[1].value, curve.keys()[1].value);
    for time in [0.0, 0.125, 0.25, 0.5, 0.875, 1.0] {
        assert!((curve.evaluate(time).unwrap() - time * time).abs() < 1e-6);
    }
    let ease = TweenEase::curve(curve.clone());
    drop(curve);
    assert_eq!(ease.evaluate(0.5).unwrap(), 0.25);
    assert_eq!(ease.evaluate(-1.0).unwrap(), 0.0);
    assert_eq!(ease.evaluate(2.0).unwrap(), 1.0);
}

#[test]
fn baking_invokes_user_code_only_during_construction() {
    let mut calls = 0;
    let curve = TweenCurve::bake(
        |t| {
            calls += 1;
            t * t
        },
        5,
    )
    .unwrap();
    assert_eq!(calls, 5);
    assert_eq!(curve.evaluate(0.25).unwrap(), 0.0625);
    assert_eq!(curve.evaluate(0.375).unwrap(), 0.15625);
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
        assert!(TweenCurve::create(&keys, Mode::CubicHermite).is_err());
    }
    assert!(TweenCurve::bake(|_| f32::INFINITY, 2).is_err());
    assert!(TweenCurve::bake(|t| t, 65_537).is_err());
    assert!(TweenEase::in_back(-1.0).is_err());
    assert!(TweenEase::out_elastic(1.0, 0.0).is_err());
    assert!(TweenEase::in_out_elastic(f32::NAN, 1.0).is_err());
}

#[test]
fn parameterized_defaults_match_the_existing_penner_functions() {
    for ease in [
        TweenEase::in_back(f32::MAX).unwrap(),
        TweenEase::out_back(f32::MAX).unwrap(),
        TweenEase::in_out_back(f32::MAX).unwrap(),
    ] {
        assert_eq!(ease.evaluate(0.0).unwrap(), 0.0);
        assert_eq!(ease.evaluate(1.0).unwrap(), 1.0);
    }
    for (ease, kind) in [
        (TweenEase::in_back(1.70158).unwrap(), EaseKind::InBack),
        (TweenEase::out_back(1.70158).unwrap(), EaseKind::OutBack),
        (
            TweenEase::in_out_back(1.70158).unwrap(),
            EaseKind::InOutBack,
        ),
        (
            TweenEase::in_elastic(1.0, 0.3).unwrap(),
            EaseKind::InElastic,
        ),
        (
            TweenEase::out_elastic(1.0, 0.3).unwrap(),
            EaseKind::OutElastic,
        ),
        (
            TweenEase::in_out_elastic(1.0, 0.45).unwrap(),
            EaseKind::InOutElastic,
        ),
    ] {
        for i in 0..=100 {
            let t = i as f32 / 100.0;
            assert!(
                (ease.evaluate(t).unwrap() - kind.func()(t)).abs() < 2e-6,
                "{kind:?} at {t}"
            );
        }
    }
}

#[cfg(feature = "dimension-3d")]
#[test]
fn curve_playback_uses_native_values_and_distinguishes_yoyo_from_rewind() {
    use acacia_ecs::{transform3d::LocalTransform3D, world::World};
    use acacia_tween::{
        TweenClip, TweenClock, TweenCycleMode, TweenSettings, TweenTarget, TweenUpdatePhase,
        runtime,
    };
    use glam::Vec3;
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    let curve = TweenCurve::bake(|t| t * t, 5).unwrap();
    for (mode, expected) in [
        (TweenCycleMode::Yoyo, 9.375),
        (TweenCycleMode::Rewind, 5.625),
    ] {
        let entity = world.spawn();
        world.add_component(entity, LocalTransform3D::identity());
        let clip = TweenClip::to(
            TweenTarget::local_position_3d(entity).unwrap(),
            Vec3::X * 10.0,
            1.0,
            TweenSettings {
                ease: TweenEase::curve(curve.clone()),
                repeat: match mode {
                    TweenCycleMode::Yoyo => acacia_tween::TweenRepeat::yoyo(1).unwrap(),
                    TweenCycleMode::Rewind => acacia_tween::TweenRepeat::rewind(1).unwrap(),
                    _ => acacia_tween::TweenRepeat::restart(2).unwrap(),
                },
                ..Default::default()
            },
        )
        .unwrap();
        let handle = clip.play(&mut world).unwrap();
        runtime::advance(
            &mut world,
            1.25,
            TweenClock::Scaled,
            TweenUpdatePhase::Update,
        )
        .unwrap();
        assert_eq!(
            world
                .get_component::<LocalTransform3D>(entity)
                .unwrap()
                .position
                .x,
            expected
        );
        handle.kill(&mut world).unwrap();
    }
}

#[cfg(feature = "ffi")]
#[test]
fn raw_curve_ownership_and_boundary_validation_do_not_require_a_world() {
    use acacia_scripting_core::StatusCode;
    use acacia_tween::ffi::{
        acacia_tween_curve_create, acacia_tween_curve_evaluate, acacia_tween_curve_release,
    };
    let keys = [key(0.0, 0.0, 0.0), key(1.0, 1.0, 2.0)];
    let mut pointer = std::ptr::null_mut();
    let mut value = 0.0;
    // SAFETY: input/output storage is valid and aligned; the returned ownership is
    // used only before being released, exactly once, at the end of this scope.
    unsafe {
        assert_eq!(
            acacia_tween_curve_create(keys.as_ptr(), 2, 1, Out::from(&mut pointer)),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_tween_curve_evaluate(pointer, 0.5, Out::from(&mut value)),
            StatusCode::Ok
        );
        assert_eq!(value, 0.25);
        assert_eq!(
            acacia_tween_curve_evaluate(pointer, f32::NAN, Out::from(&mut value)),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_tween_curve_release(pointer), StatusCode::Ok);
        assert_eq!(
            acacia_tween_curve_create(keys.as_ptr(), 2, 99, Out::from(&mut pointer)),
            StatusCode::InvalidArgument
        );
        assert!(pointer.is_null());
        assert_eq!(acacia_tween_curve_release(pointer), StatusCode::Ok);
    }
}
