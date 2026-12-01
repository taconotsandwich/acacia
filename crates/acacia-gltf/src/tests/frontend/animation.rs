use acacia_curve::{CurveInterpolation};
// A cubic-spline rotation channel with two keys: identity at t=0 and a
// 90-degree yaw at t=1. In/out tangents are zero. Layout per key is
// [in-tangent, value, out-tangent].
fn cubic_rotation() -> RawQuat {
    RawQuat {
        times: vec![0.0, 1.0],
        values: vec![
            [0.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
            [0.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 0.0],
            [
                0.0,
                std::f32::consts::FRAC_1_SQRT_2,
                0.0,
                std::f32::consts::FRAC_1_SQRT_2,
            ],
            [0.0, 0.0, 0.0, 0.0],
        ],
        interp: Interp::Cubic,
    }
}

#[test]
fn cubic_spline_resamples_to_dense_linear_keys() {
    let accum = BoneAccum {
        rotation: Some(cubic_rotation()),
        ..Default::default()
    };
    let track = finalize_bone_track(0, accum, 30.0, CubicSplineMode::Resample);

    assert_eq!(track.interpolation, CurveInterpolation::Linear);
    assert!(
        track.rotations.len() >= 10,
        "expected a dense resample, got {} keys",
        track.rotations.len()
    );
    let first = track.rotations.first().unwrap().value;
    let last = track.rotations.last().unwrap().value;
    assert!((first.w - 1.0).abs() < 1e-3, "first key should be identity");
    assert!(
        (last.y - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3,
        "last key should reach the 90-degree yaw"
    );
}

#[test]
fn cubic_spline_keyframes_mode_keeps_value_keys() {
    let accum = BoneAccum {
        rotation: Some(cubic_rotation()),
        ..Default::default()
    };
    let track = finalize_bone_track(0, accum, 30.0, CubicSplineMode::Keyframes);

    // Native keyframe count is preserved; tangents are dropped and the
    // interpolation collapses to linear.
    assert_eq!(track.rotations.len(), 2);
    assert_eq!(track.interpolation, CurveInterpolation::Linear);
    assert!((track.rotations[0].value.w - 1.0).abs() < 1e-3);
    assert!((track.rotations[1].value.y - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3);
}

#[test]
fn linear_rotation_passes_through_natively() {
    let accum = BoneAccum {
        rotation: Some(RawQuat {
            times: vec![0.0, 1.0],
            values: vec![
                [0.0, 0.0, 0.0, 1.0],
                [
                    0.0,
                    std::f32::consts::FRAC_1_SQRT_2,
                    0.0,
                    std::f32::consts::FRAC_1_SQRT_2,
                ],
            ],
            interp: Interp::Linear,
        }),
        ..Default::default()
    };
    let track = finalize_bone_track(0, accum, 30.0, CubicSplineMode::Resample);

    assert_eq!(track.interpolation, CurveInterpolation::Linear);
    assert_eq!(track.rotations.len(), 2);
}
