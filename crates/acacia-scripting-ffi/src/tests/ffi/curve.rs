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
        in_weight: 0.0,
        out_weight: 0.0,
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
            in_weight: None,
            out_weight: None,
            ease: None,
        })
        .collect();
    for interpolation in [
        CurveInterpolation::Step,
        CurveInterpolation::Linear,
        CurveInterpolation::CubicSpline,
        CurveInterpolation::CubicHermite,
    ] {
        let curve = Curve::new(typed.to_vec(), interpolation).unwrap();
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
    let typed = [CurveKey::with_ease(0.0, 0.0, Ease::InQuad), CurveKey::new(1.0, 2.0_f32)];
    let curve = Curve::new(typed.to_vec(), CurveInterpolation::Linear).unwrap();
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
fn an_invalid_ease_on_the_key_that_ends_a_segment_is_refused_unless_stepped() {
    let invalid = FfiCurveKey {
        ease: FfiEase {
            tag: u32::MAX,
            ..FfiEase::default()
        },
        flags: BOTH_TANGENTS | FLAG_HAS_EASE,
        ..float_key(1.0, 2.0, 0.0, 0.0)
    };
    let keys = [float_key(0.0, 0.0, 0.0, 0.0), invalid, float_key(2.0, 1.0, 0.0, 0.0)];
    for interpolation in [
        CurveInterpolation::Linear,
        CurveInterpolation::CubicSpline,
        CurveInterpolation::CubicHermite,
    ] {
        for time in [0.5, 1.5] {
            assert_eq!(
                sample(&keys, interpolation, time).0,
                StatusCode::InvalidArgument,
                "{interpolation:?} at {time}"
            );
        }
    }
    assert_eq!(
        sample(&keys, CurveInterpolation::Step, 0.5),
        (StatusCode::Ok, float_value(0.0))
    );
    assert_eq!(
        sample(&keys, CurveInterpolation::Step, 1.5),
        (StatusCode::Ok, float_value(2.0))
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
            in_weight: None,
            out_weight: None,
            ease: (key.flags & FLAG_HAS_EASE != 0).then_some(Ease::InQuad),
        })
        .collect();
    for interpolation in [CurveInterpolation::Linear, CurveInterpolation::CubicHermite] {
        for pre in EXTRAPOLATIONS {
            for post in EXTRAPOLATIONS {
                let curve = Curve::new(typed.clone(), interpolation)
                    .unwrap()
                    .with_pre_extrapolation(pre)
                    .with_post_extrapolation(post);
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

#[test]
fn weighted_keys_sample_as_the_curve_crate_does_and_bad_weights_are_refused() {
    let weighted = |time, value, in_tangent, out_tangent, in_weight, out_weight| FfiCurveKey {
        in_weight,
        out_weight,
        flags: BOTH_TANGENTS | FLAG_HAS_IN_WEIGHT | FLAG_HAS_OUT_WEIGHT,
        ..float_key(time, value, in_tangent, out_tangent)
    };
    let keys = [
        weighted(0.0, 0.0, 0.0, 3.0, 0.0, 0.9),
        FfiCurveKey {
            in_weight: 0.1,
            flags: BOTH_TANGENTS | FLAG_HAS_IN_WEIGHT,
            ..float_key(2.0, 1.0, -1.0, 0.5)
        },
    ];
    let mut arriving = CurveKey::hermite(2.0, 1.0_f32, -1.0, 0.5);
    arriving.in_weight = Some(0.1);
    let curve = Curve::new(
        vec![CurveKey::weighted(0.0, 0.0, 0.0, 3.0, 0.0, 0.9), arriving],
        CurveInterpolation::CubicHermite,
    )
    .unwrap();
    for time in [0.2, 0.9, 1.6] {
        assert_eq!(
            sample(&keys, CurveInterpolation::CubicHermite, time),
            (StatusCode::Ok, float_value(curve.sample(time))),
            "{time}"
        );
    }

    let validate = |keys: &[FfiCurveKey]| {
        // SAFETY: `keys` holds `keys.len()` readable keys.
        unsafe {
            acacia_curve_validate_keys(
                keys.as_ptr(),
                keys.len() as u32,
                CurveInterpolation::CubicHermite as u8,
                FLOAT_SHAPE,
                0,
            )
        }
    };
    assert_eq!(validate(&keys), StatusCode::Ok);
    let too_long = [weighted(0.0, 0.0, 0.0, 3.0, 0.0, 1.5), keys[1]];
    assert_eq!(validate(&too_long), StatusCode::InvalidArgument);
}

fn sample_derivative(
    keys: &[FfiCurveKey],
    interpolation: CurveInterpolation,
    [pre, post]: [CurveExtrapolation; 2],
    shape: u8,
    time: f32,
) -> (StatusCode, FfiCurveValue) {
    out_value(|output| {
        // SAFETY: `keys` holds `keys.len()` readable keys and `output` is a live slot.
        unsafe {
            acacia_curve_sample_derivative(
                keys.as_ptr(),
                keys.len() as u32,
                interpolation as u8,
                pre as u8,
                post as u8,
                shape,
                time,
                output,
            )
        }
    })
}

#[test]
fn derivatives_match_the_curve_crate_for_every_extrapolation() {
    let keys = [
        float_key(0.0, 0.0, 1.0, 4.0),
        float_key(1.0, 2.0, -1.0, 0.5),
        float_key(3.0, 1.0, 3.0, -2.0),
    ];
    let typed: Vec<CurveKey<f32>> = keys
        .iter()
        .map(|key| CurveKey::hermite(key.time, key.value.x, key.in_tangent.x, key.out_tangent.x))
        .collect();
    for interpolation in [CurveInterpolation::Linear, CurveInterpolation::CubicHermite] {
        for pre in EXTRAPOLATIONS {
            for post in EXTRAPOLATIONS {
                let curve = Curve::new(typed.clone(), interpolation)
                    .unwrap()
                    .with_pre_extrapolation(pre)
                    .with_post_extrapolation(post);
                for time in [-4.5, -0.75, 0.5, 2.0, 3.25, 7.0] {
                    assert_eq!(
                        sample_derivative(&keys, interpolation, [pre, post], FLOAT_SHAPE, time),
                        (StatusCode::Ok, float_value(curve.sample_derivative(time))),
                        "{interpolation:?} {pre:?}/{post:?} at {time}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_rotation_derivative_crosses_as_its_angular_velocity() {
    let quat = |q: Quaternion| FfiCurveValue {
        x: q.x,
        y: q.y,
        z: q.z,
        w: q.w,
    };
    let key = |time, q| FfiCurveKey {
        time,
        value: quat(q),
        flags: 0,
        ..float_key(time, 0.0, 0.0, 0.0)
    };
    let quarter = Quaternion::create_from_axis_angle(Vector3::UNIT_Z, core::f32::consts::FRAC_PI_2);
    let keys = [key(0.0, Quaternion::IDENTITY), key(1.0, quarter)];
    let curve = Curve::new(
        vec![CurveKey::new(0.0, Quaternion::IDENTITY), CurveKey::new(1.0, quarter)],
        CurveInterpolation::Linear,
    )
    .unwrap();
    let velocity = curve.sample_derivative(0.5);
    let clamp = [CurveExtrapolation::Clamp; 2];
    assert_eq!(
        sample_derivative(&keys, CurveInterpolation::Linear, clamp, 6, 0.5),
        (
            StatusCode::Ok,
            FfiCurveValue {
                x: velocity.x,
                y: velocity.y,
                z: velocity.z,
                w: 0.0,
            }
        )
    );
    assert_eq!(
        sample_derivative(&keys, CurveInterpolation::Linear, clamp, 6, f32::NAN).0,
        StatusCode::InvalidArgument
    );
}

#[test]
fn a_scalar_curve_keeps_its_span_and_modes_sorts_its_keys_and_refuses_bad_ones() {
    let keys = [float_key(0.5, 1.0, 0.0, 0.0), float_key(2.0, 0.25, 0.0, 0.0)];
    let modes = [
        CurveInterpolation::Linear as u8,
        CurveExtrapolation::Linear as u8,
        CurveExtrapolation::PingPong as u8,
    ];
    let curve = scalar_curve_from_ffi(&keys, modes[0], modes[1], modes[2]).expect("valid keys");
    assert_eq!(curve.duration(), 2.0);
    assert_eq!(curve.interpolation(), CurveInterpolation::Linear);
    assert_eq!(curve.pre_extrapolation(), CurveExtrapolation::Linear);
    assert_eq!(curve.post_extrapolation(), CurveExtrapolation::PingPong);
    assert_eq!(curve.sample(1.25), 0.625);

    let unordered = [keys[1], keys[0]];
    assert_eq!(
        scalar_curve_from_ffi(&unordered, modes[0], modes[1], modes[2]),
        Ok(curve)
    );
    let same_time = [keys[0], keys[0]];
    assert_eq!(
        scalar_curve_from_ffi(&same_time, modes[0], modes[1], modes[2]),
        Err(StatusCode::InvalidArgument)
    );
    assert!(scalar_curve_from_ffi(&keys, u8::MAX, modes[1], modes[2]).is_err());
    assert!(scalar_curve_from_ffi(&keys, modes[0], u8::MAX, modes[2]).is_err());
    assert!(scalar_curve_from_ffi(&keys, modes[0], modes[1], u8::MAX).is_err());
}

/// The handle C# holds for a loaded `FloatCurve` saved with `curve` as its curve.
fn loaded_float_curve(curve: serde_json::Value) -> u64 {
    let document = serde_json::json!({ "type": "acacia.curve.floatcurve", "schema": 0, "curve": curve });
    let asset = acacia_curve::engine::read_float_curve(document).unwrap();
    let handle = acacia_loader::Handle::<FloatCurve>::new(acacia_core::AssetId::new());
    acacia_loader::engine::handle_set_loading(&handle);
    assert!(acacia_loader::engine::handle_set_loaded(&handle, asset));
    acacia_scripting_core::assets::alloc_asset_handle(acacia_loader::UntypedHandle::from_typed(&handle))
}

/// What `acacia_float_curve_asset_curve` answers for `handle` with room for
/// `capacity` keys: its status, the keys it wrote, the count and the modes.
fn float_curve_asset_curve(handle: u64, capacity: u32) -> (StatusCode, Vec<FfiCurveKey>, u32, [u8; 3]) {
    let mut keys = vec![FfiCurveKey::default(); capacity as usize];
    let out_keys = if capacity == 0 {
        core::ptr::null_mut()
    } else {
        keys.as_mut_ptr()
    };
    let (mut count, mut modes) = (u32::MAX, [u8::MAX; 3]);
    let [interpolation, pre, post] = &mut modes;
    // SAFETY: `out_keys` is null or `capacity` writable keys, and every output is a live slot.
    let status = unsafe {
        acacia_float_curve_asset_curve(
            handle,
            out_keys,
            capacity,
            Out::from(&mut count),
            Out::from(interpolation),
            Out::from(pre),
            Out::from(post),
        )
    };
    (status, keys, count, modes)
}

#[test]
fn a_float_curve_asset_answers_its_count_then_its_keys() {
    let handle = loaded_float_curve(serde_json::json!({
        "interpolation": "CubicHermite",
        "pre_extrapolation": "Loop",
        "post_extrapolation": "PingPong",
        "keys": [
            { "time": 0.0, "value": 1.0, "out_tangent": 2.0, "out_weight": 0.25 },
            { "time": 0.5, "value": 3.0, "ease": "InQuad" },
            { "time": 2.0, "value": -1.0, "in_tangent": 0.5, "in_weight": 0.75 },
        ],
    }));
    let modes = [
        CurveInterpolation::CubicHermite as u8,
        CurveExtrapolation::Loop as u8,
        CurveExtrapolation::PingPong as u8,
    ];

    let (status, _, count, asked) = float_curve_asset_curve(handle, 0);
    assert_eq!((status, count, asked), (StatusCode::InvalidArgument, 3, modes));
    let (status, _, count, short) = float_curve_asset_curve(handle, 2);
    assert_eq!((status, count, short), (StatusCode::InvalidArgument, 3, modes));

    let (status, keys, count, written) = float_curve_asset_curve(handle, 3);
    assert_eq!((status, count, written), (StatusCode::Ok, 3, modes));
    let asset = loaded_asset::<FloatCurve>(handle).unwrap();
    let read = scalar_curve_from_ffi(&keys, modes[0], modes[1], modes[2]).unwrap();
    assert_eq!(&read, asset.curve(), "the keys read back as the curve they came from");
    assert_eq!(keys[1].flags, FLAG_HAS_EASE);

    assert_eq!(crate::ffi::asset::acacia_asset_handle_release(handle), StatusCode::Ok);
}

#[test]
fn a_float_curve_asset_without_keys_answers_none() {
    let handle = loaded_float_curve(serde_json::json!({ "keys": [], "interpolation": "Step" }));
    let (status, _, count, modes) = float_curve_asset_curve(handle, 0);
    assert_eq!(
        (status, count, modes),
        (StatusCode::Ok, 0, [CurveInterpolation::Step as u8, 0, 0])
    );
    assert_eq!(crate::ffi::asset::acacia_asset_handle_release(handle), StatusCode::Ok);
}

/// `slot` as an output, or a null one when `missing`.
fn unless<T: Copy>(missing: bool, slot: &mut T) -> Out<'_, T> {
    if missing { Out::null() } else { Out::from(slot) }
}

#[test]
fn a_float_curve_asset_read_without_a_loaded_asset_or_an_output_is_refused() {
    let (status, _, count, _) = float_curve_asset_curve(99_999, 4);
    assert_eq!((status, count), (StatusCode::InvalidArgument, u32::MAX));

    let handle = loaded_float_curve(serde_json::json!({ "keys": [] }));
    for missing in 0..4 {
        let (mut count, mut modes) = (0_u32, [0_u8; 3]);
        let [interpolation, pre, post] = &mut modes;
        // SAFETY: a null key pointer asks for the count, and every non-null output is a live slot.
        let status = unsafe {
            acacia_float_curve_asset_curve(
                handle,
                core::ptr::null_mut(),
                0,
                unless(missing == 0, &mut count),
                unless(missing == 1, interpolation),
                unless(missing == 2, pre),
                unless(missing == 3, post),
            )
        };
        assert_eq!(status, StatusCode::InvalidArgument, "output {missing} is null");
    }
    assert_eq!(crate::ffi::asset::acacia_asset_handle_release(handle), StatusCode::Ok);
}
