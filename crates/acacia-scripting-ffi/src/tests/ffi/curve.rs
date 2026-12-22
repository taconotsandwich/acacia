use super::*;
use acacia_ffi_abi::out_value;

/// `ValueShape::Float` on the wire.
const FLOAT_SHAPE: u8 = 2;
/// Wire flags: bit 0 carries the in tangent, bit 1 the out tangent.
const BOTH_TANGENTS: u32 = 0b011;

fn float_value(x: f32) -> FfiCurveValue {
    FfiCurveValue {
        x,
        ..FfiCurveValue::default()
    }
}

fn float_key(time: f32, value: f32, in_tangent: f32, out_tangent: f32) -> FfiCurveKey {
    FfiCurveKey {
        time,
        value: float_value(value),
        in_tangent: float_value(in_tangent),
        out_tangent: float_value(out_tangent),
        ease: FfiEase::default(),
        flags: BOTH_TANGENTS,
    }
}

fn sample(keys: &[FfiCurveKey], interpolation: CurveInterpolation, time: f32) -> (StatusCode, FfiCurveValue) {
    sample_extrapolated(keys, interpolation, [CurveExtrapolation::Clamp as u8; 2], time)
}

fn sample_extrapolated(
    keys: &[FfiCurveKey],
    interpolation: CurveInterpolation,
    [pre, post]: [u8; 2],
    time: f32,
) -> (StatusCode, FfiCurveValue) {
    out_value(|output| {
        // SAFETY: `keys` holds `keys.len()` readable keys and `output` is a live slot.
        unsafe {
            acacia_curve_sample(
                keys.as_ptr(),
                keys.len() as u32,
                interpolation as u8,
                pre,
                post,
                FLOAT_SHAPE,
                time,
                output,
            )
        }
    })
}

fn wrap(first: f32, last: f32, [pre, post]: [CurveExtrapolation; 2], time: f32) -> (StatusCode, f32) {
    // SAFETY: `output` is a live slot.
    out_value(|output| unsafe { acacia_curve_wrap_time(first, last, pre as u8, post as u8, time, output) })
}

const EXTRAPOLATIONS: [CurveExtrapolation; 5] = [
    CurveExtrapolation::Clamp,
    CurveExtrapolation::Loop,
    CurveExtrapolation::PingPong,
    CurveExtrapolation::LoopWithOffset,
    CurveExtrapolation::Linear,
];

#[test]
fn sampling_matches_the_curve_crate_for_every_interpolation() {
    let keys = [
        float_key(0.0, 0.0, 1.0, 4.0),
        float_key(1.0, 2.0, -1.0, 0.5),
        float_key(2.0, 1.0, 3.0, -2.0),
        float_key(3.0, 5.0, 0.25, 1.0),
    ];
    let typed: Vec<CurveKey<f32>> = keys
        .iter()
        .map(|key| CurveKey {
            time: key.time,
            value: key.value.x,
            in_tangent: Some(key.in_tangent.x),
            out_tangent: Some(key.out_tangent.x),
            ease: None,
        })
        .collect();
    for interpolation in [
        CurveInterpolation::Step,
        CurveInterpolation::Linear,
        CurveInterpolation::CubicSpline,
        CurveInterpolation::CubicHermite,
    ] {
        let curve = Curve::try_new(&typed, interpolation).unwrap();
        for time in [0.25, 1.0, 1.5, 2.75] {
            assert_eq!(
                sample(&keys, interpolation, time),
                (StatusCode::Ok, float_value(curve.sample(time))),
                "{interpolation:?} at {time}"
            );
        }
    }
}

#[test]
fn an_eased_key_shapes_its_segment_and_an_invalid_ease_is_refused() {
    let eased = FfiCurveKey {
        ease: acacia_curve::engine::ease_to_wire(Ease::InQuad).into(),
        flags: FLAG_HAS_EASE,
        ..float_key(0.0, 0.0, 0.0, 0.0)
    };
    let keys = [eased, float_key(1.0, 2.0, 0.0, 0.0)];
    let typed = [
        CurveKey {
            time: 0.0,
            value: 0.0,
            in_tangent: None,
            out_tangent: None,
            ease: Some(Ease::InQuad),
        },
        CurveKey::new(1.0, 2.0_f32),
    ];
    let curve = Curve::try_new(&typed, CurveInterpolation::Linear).unwrap();
    assert_eq!(
        sample(&keys, CurveInterpolation::Linear, 0.5),
        (StatusCode::Ok, float_value(curve.sample(0.5)))
    );
    assert_ne!(curve.sample(0.5), 1.0, "the ease must bend the linear segment");

    let invalid = [
        FfiCurveKey {
            ease: FfiEase {
                tag: u32::MAX,
                ..FfiEase::default()
            },
            ..eased
        },
        keys[1],
    ];
    assert_eq!(
        sample(&invalid, CurveInterpolation::Linear, 0.5).0,
        StatusCode::InvalidArgument
    );
}

#[test]
fn sampling_continues_past_the_keys_as_the_curve_crate_does() {
    let keys = [
        FfiCurveKey {
            ease: acacia_curve::engine::ease_to_wire(Ease::InQuad).into(),
            flags: BOTH_TANGENTS | FLAG_HAS_EASE,
            ..float_key(0.0, 0.0, 1.0, 4.0)
        },
        float_key(1.0, 2.0, -1.0, 0.5),
        float_key(3.0, 1.0, 3.0, -2.0),
    ];
    let typed: Vec<CurveKey<f32>> = keys
        .iter()
        .map(|key| CurveKey {
            time: key.time,
            value: key.value.x,
            in_tangent: Some(key.in_tangent.x),
            out_tangent: Some(key.out_tangent.x),
            ease: (key.flags & FLAG_HAS_EASE != 0).then_some(Ease::InQuad),
        })
        .collect();
    for interpolation in [CurveInterpolation::Linear, CurveInterpolation::CubicHermite] {
        for pre in EXTRAPOLATIONS {
            for post in EXTRAPOLATIONS {
                let mut curve = Curve::try_new(&typed, interpolation).unwrap();
                curve.pre_extrapolation = pre;
                curve.post_extrapolation = post;
                for time in [-4.5, -0.75, 1.5, 3.25, 7.0] {
                    assert_eq!(
                        sample_extrapolated(&keys, interpolation, [pre as u8, post as u8], time),
                        (StatusCode::Ok, float_value(curve.sample(time))),
                        "{interpolation:?} {pre:?}/{post:?} at {time}"
                    );
                }
            }
        }
    }
    let invalid = sample_extrapolated(&keys, CurveInterpolation::Linear, [0, 5], 4.0);
    assert_eq!(invalid.0, StatusCode::InvalidArgument);
    let invalid = sample_extrapolated(&keys, CurveInterpolation::Linear, [9, 0], 4.0);
    assert_eq!(invalid.0, StatusCode::InvalidArgument);
}

#[test]
fn a_stepped_read_wraps_its_time_into_the_keys() {
    use CurveExtrapolation::{Clamp, Linear, Loop, PingPong};
    assert_eq!(wrap(1.0, 3.0, [Clamp, Loop], 4.5), (StatusCode::Ok, 2.5));
    assert_eq!(wrap(1.0, 3.0, [PingPong, Clamp], 0.5), (StatusCode::Ok, 1.5));
    assert_eq!(wrap(1.0, 3.0, [Linear, Linear], 9.0), (StatusCode::Ok, 3.0));
    assert_eq!(wrap(1.0, 3.0, [Clamp, Clamp], f32::NAN).0, StatusCode::InvalidArgument);
    assert_eq!(wrap(3.0, 1.0, [Loop, Loop], 2.0).0, StatusCode::InvalidArgument);
    let invalid = out_value(|output| {
        // SAFETY: `output` is a live slot.
        unsafe { acacia_curve_wrap_time(1.0, 3.0, 7, 0, 0.0, output) }
    });
    assert_eq!(invalid.0, StatusCode::InvalidArgument);
}
