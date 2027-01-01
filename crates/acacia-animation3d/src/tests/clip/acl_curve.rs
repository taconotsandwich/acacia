use acacia_core::engine::ToScript;
use std::sync::Arc;

use acacia_binary::typed_payload;
use acacia_core::{Quaternion, Vector3};
use acacia_curve::{Curve, CurveExtrapolation, CurveInterpolation, CurveKey};
use proptest::prelude::*;
use serde::{Deserialize, Serialize};

use crate::clip::acl_curve::{
    AclCurveBacking, AclCurveValue, AclKeys, CURVE_FORMAT, CURVE_MAGIC, CurveCompressionError, CurveKeys, CurvePayload,
    compress_curve, serde_curve,
};
use crate::clip::acl_keyframes::Keyframes;

#[derive(Serialize, Deserialize)]
struct WrappedCurve<T: AclCurveValue>(#[serde(with = "serde_curve")] Curve<T>);

fn kf<T>(time: f32, value: T) -> CurveKey<T> {
    CurveKey::new(time, value)
}

fn encode_curve<T: AclCurveValue>(curve: &Curve<T>) -> Vec<u8> {
    typed_payload::encode("curve", &WrappedCurve(curve.clone())).unwrap()
}

fn roundtrip<T: AclCurveValue>(curve: &Curve<T>) -> Curve<T> {
    typed_payload::decode::<WrappedCurve<T>>("curve", &encode_curve(curve))
        .unwrap()
        .0
}

fn assert_packed_step_holds_source_keys<T>(source: &Curve<T>, packed: &Curve<T>, sample: fn(&Curve<T>, f32) -> T)
where
    T: AclCurveValue + PartialEq + std::fmt::Debug + acacia_curve::CurveValue,
{
    assert!(acacia_curve::engine::curve_is_compressed(packed));
    for index in 0..source.len() {
        let time = source.key(index).unwrap().time;
        let next = source.key(index + 1).map_or(time + 1.0, |key| key.time);
        for (time, held) in [
            (time.next_down(), index.saturating_sub(1)),
            (time, index),
            ((time + next) * 0.5, index),
        ] {
            for curve in [source, packed] {
                assert_eq!(sample(curve, time), curve.key(held).unwrap().value, "at {time}");
            }
        }
    }
}

#[test]
fn compressed_scalar_vector_rotation_and_constant_curves_use_the_shared_sampler() {
    for interpolation in [
        CurveInterpolation::Step,
        CurveInterpolation::Linear,
        CurveInterpolation::CubicSpline,
    ] {
        let scalar = Curve::new(
            (0..256).map(|i| kf(i as f32 / 60.0, (i as f32 * 0.09).sin())).collect(),
            interpolation,
        )
        .unwrap();
        let vector = Curve::new(
            scalar
                .keys()
                .map(|key| kf(key.time, Vector3::new(key.value, key.value * 2.0, 4.0)))
                .collect(),
            interpolation,
        )
        .unwrap();
        let rotation = Curve::new(
            scalar
                .keys()
                .map(|key| {
                    kf(
                        key.time,
                        glam::Quat::from_euler(glam::EulerRot::XYZ, key.value, key.value * 0.4, key.value * 0.2)
                            .to_script(),
                    )
                })
                .collect(),
            interpolation,
        )
        .unwrap();
        let scalar_packed = roundtrip(&compress_curve(&scalar, 0.001).unwrap());
        let vector_packed = roundtrip(&compress_curve(&vector, 0.001).unwrap());
        let rotation_packed = roundtrip(&compress_curve(&rotation, 0.001).unwrap());
        assert!(acacia_curve::engine::curve_is_compressed(&scalar_packed));
        assert!(acacia_curve::engine::curve_is_compressed(&vector_packed));
        assert!(acacia_curve::engine::curve_is_compressed(&rotation_packed));
        assert!(encode_curve(&vector_packed).len() < encode_curve(&vector).len());
        for i in (0..2048).rev() {
            let time = ((i * 347) % 2048) as f32 / 400.0 - 0.25;
            assert!(scalar.sample(time).error(scalar_packed.sample(time)) <= 0.001);
            assert!(vector.sample(time).error(vector_packed.sample(time)) <= 0.001);
            assert!(rotation.sample(time).error(rotation_packed.sample(time)) <= 0.001);
        }
        if interpolation == CurveInterpolation::Step {
            assert_packed_step_holds_source_keys(&scalar, &scalar_packed, Curve::<f32>::sample);
            assert_packed_step_holds_source_keys(&vector, &vector_packed, Curve::<Vector3>::sample);
            assert_packed_step_holds_source_keys(&rotation, &rotation_packed, Curve::<Quaternion>::sample);
        }
        assert!(scalar_packed.key(256).is_none());
        assert_eq!(scalar_packed.key(255).unwrap().time, scalar.key(255).unwrap().time);
    }
    let constant = Curve::new(
        (0..128).map(|i| kf(i as f32, Vector3::ONE)).collect(),
        CurveInterpolation::Linear,
    )
    .unwrap();
    let packed = compress_curve(&constant, 0.001).unwrap();
    let backing = acacia_curve::engine::curve_compressed_backing(&packed)
        .and_then(|b| b.as_any().downcast_ref::<AclCurveBacking<Vector3>>())
        .expect("constant components should compress");
    assert!(backing.keys.values.as_bytes().len() < 100);
    assert_eq!(roundtrip(&packed).sample(32.5), Vector3::ONE);
}

#[test]
fn compressed_curves_keep_their_extrapolation() {
    let source = Curve::new(
        (0..128).map(|i| kf(i as f32 / 60.0, (i as f32 * 0.09).sin())).collect(),
        CurveInterpolation::Linear,
    )
    .unwrap()
    .with_pre_extrapolation(CurveExtrapolation::PingPong)
    .with_post_extrapolation(CurveExtrapolation::LoopWithOffset);
    let packed = compress_curve(&source, 0.001).unwrap();
    assert!(acacia_curve::engine::curve_is_compressed(&packed));
    for curve in [packed.clone(), roundtrip(&packed), roundtrip(&source)] {
        assert_eq!(curve.pre_extrapolation(), CurveExtrapolation::PingPong);
        assert_eq!(curve.post_extrapolation(), CurveExtrapolation::LoopWithOffset);
    }
    let after = 127.0 / 60.0 + 0.5;
    assert!((source.sample(after) - roundtrip(&packed).sample(after)).abs() <= 0.003);
}

#[test]
fn strict_bounds_keep_lossless_values_and_invalid_sources_report_errors() {
    let source = Curve::new(
        (0..128).map(|i| kf(i as f32, (i as f32).sin() * 1e6)).collect(),
        CurveInterpolation::CubicSpline,
    )
    .unwrap();
    let packed = compress_curve(&source, 1e-8).unwrap();
    assert!(!acacia_curve::engine::curve_is_compressed(&packed));
    for time in [0.0, 32.54, 100.78, 128.0] {
        assert_eq!(source.sample(time).to_bits(), packed.sample(time).to_bits());
    }
    assert!(!acacia_curve::engine::curve_is_compressed(
        &compress_curve(&source, 0.0).unwrap()
    ));
    for limit in [-1.0, f32::NAN, f32::INFINITY] {
        assert!(matches!(
            compress_curve(&source, limit),
            Err(CurveCompressionError::InvalidErrorLimit)
        ));
    }
    for source in [
        vec![kf(0.0, f32::NAN)],
        vec![kf(-1.0, 0.0)],
        vec![kf(0.0, 0.0), kf(0.0, 1.0)],
        vec![kf(f32::INFINITY, 0.0)],
    ] {
        assert!(matches!(
            compress_curve(
                &acacia_curve::engine::curve_from_unchecked_keys(source, CurveInterpolation::Linear),
                0.001
            ),
            Err(CurveCompressionError::InvalidCurve(_))
        ));
    }
    let empty = Curve::<Vector3>::new(Vec::new(), CurveInterpolation::Linear).unwrap();
    assert!(roundtrip(&compress_curve(&empty, 0.001).unwrap()).is_empty());
}

#[test]
fn compressed_payload_rejects_malformed_headers_ranges_and_keys() {
    let valid = CurvePayload::<f32> {
        magic: CURVE_MAGIC,
        version: CURVE_FORMAT,
        keys: CurveKeys::Acl(AclKeys {
            times: vec![0.0, 1.0],
            values: Keyframes::encode(&[[0.0; 4], [1.0; 4]], 1, 0.0).unwrap(),
        }),
        interpolation: CurveInterpolation::Linear,
        pre_extrapolation: CurveExtrapolation::Clamp,
        post_extrapolation: CurveExtrapolation::Loop,
    };
    let make = || CurvePayload::<f32> {
        magic: valid.magic,
        version: valid.version,
        keys: valid.keys.clone(),
        interpolation: valid.interpolation,
        pre_extrapolation: valid.pre_extrapolation,
        post_extrapolation: valid.post_extrapolation,
    };
    let encode = |payload: &CurvePayload<f32>| typed_payload::encode("curve", payload).unwrap();
    let accepted = typed_payload::decode::<WrappedCurve<f32>>("curve", &encode(&valid))
        .unwrap()
        .0;
    assert_eq!(accepted.sample(0.5), 0.5);
    assert_eq!(accepted.post_extrapolation(), CurveExtrapolation::Loop);
    assert_eq!(accepted.sample(1.25), 0.25);
    let bytes = encode(&valid);
    for end in 0..bytes.len() {
        assert!(typed_payload::decode::<WrappedCurve<f32>>("curve", &bytes[..end]).is_err());
    }
    let mut wrong_magic = make();
    wrong_magic.magic = 0;
    let mut wrong_version = make();
    wrong_version.version += 1;
    for payload in [wrong_magic, wrong_version] {
        assert!(typed_payload::decode::<WrappedCurve<f32>>("curve", &encode(&payload)).is_err());
    }
    for corrupt in 0..5 {
        let mut payload = make();
        let CurveKeys::Acl(keys) = &mut payload.keys else {
            unreachable!()
        };
        match corrupt {
            0 => {
                keys.times.pop();
            }
            1 => {
                keys.times.push(2.0);
            }
            2 => {
                keys.values = Keyframes::encode(&[[0.0; 4]; 2], 3, 0.0).unwrap();
            }
            3 => keys.times[1] = -1.0,
            4 => keys.times[1] = keys.times[0],
            _ => unreachable!(),
        }
        assert!(
            typed_payload::decode::<WrappedCurve<f32>>("curve", &encode(&payload)).is_err(),
            "corruption {corrupt}"
        );
    }
    let malformed_rotation = CurvePayload::<Quaternion> {
        magic: CURVE_MAGIC,
        version: CURVE_FORMAT,
        keys: CurveKeys::Acl(AclKeys {
            times: vec![0.0],
            values: Keyframes::encode(&[[0.0; 4]], 4, 0.0).unwrap(),
        }),
        interpolation: CurveInterpolation::Linear,
        pre_extrapolation: CurveExtrapolation::Clamp,
        post_extrapolation: CurveExtrapolation::Clamp,
    };
    assert!(
        typed_payload::decode::<WrappedCurve<Quaternion>>(
            "curve",
            &typed_payload::encode("curve", &malformed_rotation).unwrap()
        )
        .is_err()
    );
    let _ = Arc::<AclCurveBacking<f32>>::strong_count;
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn acl_cubic_tracks_respect_error_at_random_access_times(
        values in proptest::collection::vec(-2.0_f32..2.0, 128..256),
        time in -1.0_f32..130.0,
    ) {
        let source = Curve::new(
            values.into_iter().enumerate().map(|(i, value)| kf(i as f32, value)).collect(),
            CurveInterpolation::CubicSpline,
        ).unwrap();
        let packed = roundtrip(&compress_curve(&source, 0.001).unwrap());
        prop_assert!(acacia_curve::engine::curve_is_compressed(&packed));
        prop_assert!(source.sample(time).error(packed.sample(time)) <= 0.001);
        prop_assert_eq!(
            packed.keys().map(|key| key.time.to_bits()).collect::<Vec<_>>(),
            source.keys().map(|key| key.time.to_bits()).collect::<Vec<_>>()
        );
    }
}

#[test]
fn off_grid_keys_preserve_step_boundaries_cubic_shape_and_rotation_arc() {
    for mode in [
        CurveInterpolation::Step,
        CurveInterpolation::Linear,
        CurveInterpolation::CubicSpline,
    ] {
        let keys: Vec<_> = (0..256)
            .map(|i| {
                let time = i as f32 * 0.037 + (i % 3) as f32 * 0.002;
                kf(time, (i as f32 * 0.7).sin())
            })
            .collect();
        let source = Curve::new(keys, mode).unwrap();
        let packed = roundtrip(&compress_curve(&source, 0.001).unwrap());
        assert!(acacia_curve::engine::curve_is_compressed(&packed));
        for key in source.keys() {
            for time in [key.time.next_down(), key.time, key.time.next_up(), key.time + 0.019] {
                assert!(
                    source.sample(time).error(packed.sample(time)) <= 0.001,
                    "{mode:?} at {time}"
                );
            }
        }
        let rotation = Curve::new(
            source
                .keys()
                .map(|key| {
                    kf(
                        key.time,
                        Quaternion::create_from_axis_angle(Vector3::UNIT_Y, key.value * 2.5),
                    )
                })
                .collect(),
            mode,
        )
        .unwrap();
        let packed_rotation = roundtrip(&compress_curve(&rotation, 0.001).unwrap());
        for i in 0..4096 {
            let time = (i * 173 % 4096) as f32 * 0.003;
            assert!(rotation.sample(time).error(packed_rotation.sample(time)) <= 0.001);
        }
    }
}

#[test]
fn quaternion_error_is_the_shortest_rotation_between_the_values_in_radians() {
    let turn = Quaternion::create_from_axis_angle(Vector3::UNIT_Z, 0.5);
    for (from, to, angle) in [
        (Quaternion::IDENTITY, Quaternion::IDENTITY, 0.0),
        (Quaternion::IDENTITY, turn, 0.5),
        (turn, Quaternion::IDENTITY, 0.5),
        // Both signs of a quaternion are the same rotation.
        (Quaternion::IDENTITY, -turn, 0.5),
        (
            Quaternion::create_from_axis_angle(Vector3::UNIT_X, 1.0),
            Quaternion::create_from_axis_angle(Vector3::UNIT_X, -2.0),
            3.0,
        ),
        // Four radians one way is the shorter way round the other.
        (
            Quaternion::IDENTITY,
            Quaternion::create_from_axis_angle(Vector3::UNIT_Y, 4.0),
            std::f64::consts::TAU - 4.0,
        ),
    ] {
        let error = from.error(to);
        assert!((error - angle).abs() < 1e-5, "{from:?} to {to:?}: {error}, not {angle}");
    }
}
