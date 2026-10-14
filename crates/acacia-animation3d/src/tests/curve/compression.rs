use super::*;
use crate::curve::storage::{AclKeys, CurveKeys};
use crate::curve::{CURVE_FORMAT, CURVE_MAGIC, CurveCompressionError, CurvePayload, CurveValue};
use acacia_binary::typed_payload;
use proptest::prelude::*;

fn roundtrip<T: CurveValue + serde::de::DeserializeOwned>(
    curve: &AnimationCurve<T>,
) -> AnimationCurve<T> {
    typed_payload::decode("curve", &typed_payload::encode("curve", curve).unwrap()).unwrap()
}

/// Quantization keeps exact key times, so a packed stepped curve holds the
/// same key as its source just below, at and between key times.
fn assert_packed_step_holds_source_keys<T>(
    source: &AnimationCurve<T>,
    packed: &AnimationCurve<T>,
    sample: fn(&AnimationCurve<T>, f32) -> T,
) where
    T: CurveValue + PartialEq + std::fmt::Debug,
{
    assert!(packed.is_compressed());
    for index in 0..source.len() {
        let time = source.key(index).unwrap().time;
        let next = source.key(index + 1).map_or(time + 1.0, |key| key.time);
        for (time, held) in [
            (time.next_down(), index.saturating_sub(1)),
            (time, index),
            ((time + next) * 0.5, index),
        ] {
            for curve in [source, packed] {
                assert_eq!(
                    sample(curve, time),
                    curve.key(held).unwrap().value,
                    "at {time}"
                );
            }
        }
    }
}

#[test]
fn compressed_scalar_vector_rotation_and_constant_curves_use_the_shared_sampler() {
    for interpolation in [
        InterpolationMode::Step,
        InterpolationMode::Linear,
        InterpolationMode::CubicSpline,
    ] {
        let scalar = AnimationCurve::new(
            (0..256)
                .map(|i| kf(i as f32 / 60.0, (i as f32 * 0.09).sin()))
                .collect(),
            interpolation,
        );
        let vector = AnimationCurve::new(
            scalar
                .keyframes()
                .map(|key| kf(key.time, Vec3::new(key.value, key.value * 2.0, 4.0)))
                .collect(),
            interpolation,
        );
        let rotation = AnimationCurve::new(
            scalar
                .keyframes()
                .map(|key| {
                    kf(
                        key.time,
                        Quat::from_euler(
                            glam::EulerRot::XYZ,
                            key.value,
                            key.value * 0.4,
                            key.value * 0.2,
                        ),
                    )
                })
                .collect(),
            interpolation,
        );
        let scalar_packed = roundtrip(&scalar.compressed(0.001).unwrap());
        let vector_packed = roundtrip(&vector.compressed(0.001).unwrap());
        let rotation_packed = roundtrip(&rotation.compressed(0.001).unwrap());
        assert!(scalar_packed.is_compressed());
        assert!(vector_packed.is_compressed());
        assert!(rotation_packed.is_compressed());
        assert!(
            typed_payload::encode("curve", &vector_packed)
                .unwrap()
                .len()
                < typed_payload::encode("curve", &vector).unwrap().len()
        );
        for i in (0..2048).rev() {
            let time = ((i * 347) % 2048) as f32 / 400.0 - 0.25;
            assert!(scalar.sample(time).error(scalar_packed.sample(time)) <= 0.001);
            assert!(vector.sample(time).error(vector_packed.sample(time)) <= 0.001);
            assert!(rotation.sample(time).error(rotation_packed.sample(time)) <= 0.001);
        }
        if interpolation == InterpolationMode::Step {
            assert_packed_step_holds_source_keys(
                &scalar,
                &scalar_packed,
                AnimationCurve::<f32>::sample,
            );
            assert_packed_step_holds_source_keys(
                &vector,
                &vector_packed,
                AnimationCurve::<Vec3>::sample,
            );
            assert_packed_step_holds_source_keys(
                &rotation,
                &rotation_packed,
                AnimationCurve::<Quat>::sample,
            );
        }
        assert!(scalar_packed.key(256).is_none());
        assert_eq!(
            scalar_packed.key(255).unwrap().time,
            scalar.key(255).unwrap().time
        );
    }
    let constant = AnimationCurve::new(
        (0..128).map(|i| kf(i as f32, Vec3::ONE)).collect(),
        InterpolationMode::Linear,
    );
    let packed = constant.compressed(0.001).unwrap();
    let CurveKeys::Acl(keys) = &packed.keys else {
        panic!("constant components should compress");
    };
    assert!(keys.values.as_bytes().len() < 100);
    assert_eq!(roundtrip(&packed).sample(32.5), Vec3::ONE);
}

#[test]
fn strict_bounds_keep_lossless_values_and_invalid_sources_report_errors() {
    let source = AnimationCurve::new(
        (0..128)
            .map(|i| kf(i as f32, (i as f32).sin() * 1e6))
            .collect(),
        InterpolationMode::CubicSpline,
    );
    let packed = source.compressed(1e-8).unwrap();
    assert!(!packed.is_compressed());
    for time in [0.0, 32.54, 100.78, 128.0] {
        assert_eq!(source.sample(time).to_bits(), packed.sample(time).to_bits());
    }
    assert!(!source.compressed(0.0).unwrap().is_compressed());
    for limit in [-1.0, f32::NAN, f32::INFINITY] {
        assert!(matches!(
            source.compressed(limit),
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
            AnimationCurve::new(source, InterpolationMode::Linear).compressed(0.001),
            Err(CurveCompressionError::InvalidCurve(_))
        ));
    }
    let empty = AnimationCurve::<Vec3>::new(Vec::new(), InterpolationMode::Linear);
    assert!(roundtrip(&empty.compressed(0.001).unwrap()).is_empty());
}

#[test]
fn compressed_payload_rejects_malformed_headers_ranges_and_keys() {
    let valid = CurvePayload::<f32> {
        magic: CURVE_MAGIC,
        version: CURVE_FORMAT,
        keys: CurveKeys::Acl(AclKeys {
            times: vec![0.0, 1.0],
            values: acacia_acl::Keyframes::encode(&[[0.0; 4], [1.0; 4]], 1, 0.0).unwrap(),
        }),
        interpolation: InterpolationMode::Linear,
    };
    let make = || CurvePayload::<f32> {
        magic: valid.magic,
        version: valid.version,
        keys: valid.keys.clone(),
        interpolation: valid.interpolation,
    };
    let encode = |payload: &CurvePayload<f32>| typed_payload::encode("curve", payload).unwrap();
    let accepted: AnimationCurve<f32> = typed_payload::decode("curve", &encode(&valid)).unwrap();
    assert_eq!(accepted.sample(0.5), 0.5);
    let bytes = encode(&valid);
    for end in 0..bytes.len() {
        assert!(typed_payload::decode::<AnimationCurve<f32>>("curve", &bytes[..end]).is_err());
    }
    let mut wrong_magic = make();
    wrong_magic.magic = 0;
    let mut wrong_version = make();
    wrong_version.version += 1;
    for payload in [wrong_magic, wrong_version] {
        assert!(typed_payload::decode::<AnimationCurve<f32>>("curve", &encode(&payload)).is_err());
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
                keys.values = acacia_acl::Keyframes::encode(&[[0.0; 4]; 2], 3, 0.0).unwrap();
            }
            3 => keys.times[1] = -1.0,
            4 => keys.times[1] = keys.times[0],
            _ => unreachable!(),
        }
        assert!(
            typed_payload::decode::<AnimationCurve<f32>>("curve", &encode(&payload)).is_err(),
            "corruption {corrupt}"
        );
    }
    let malformed_rotation = CurvePayload::<Quat> {
        magic: CURVE_MAGIC,
        version: CURVE_FORMAT,
        keys: CurveKeys::Acl(AclKeys {
            times: vec![0.0],
            values: acacia_acl::Keyframes::encode(&[[0.0; 4]], 4, 0.0).unwrap(),
        }),
        interpolation: InterpolationMode::Linear,
    };
    assert!(
        typed_payload::decode::<AnimationCurve<Quat>>(
            "curve",
            &typed_payload::encode("curve", &malformed_rotation).unwrap()
        )
        .is_err()
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]
    #[test]
    fn acl_cubic_tracks_respect_error_at_random_access_times(values in prop::collection::vec(-2.0_f32..2.0, 128..256), time in -1.0_f32..130.0) {
        let source = AnimationCurve::new(values.into_iter().enumerate().map(|(i, value)| kf(i as f32, value)).collect(), InterpolationMode::CubicSpline);
        let packed = roundtrip(&source.compressed(0.001).unwrap());
        prop_assert!(packed.is_compressed());
        prop_assert!(source.sample(time).error(packed.sample(time)) <= 0.001);
        prop_assert_eq!(packed.keyframes().map(|key| key.time.to_bits()).collect::<Vec<_>>(), source.keyframes().map(|key| key.time.to_bits()).collect::<Vec<_>>());
    }
}

#[test]
fn off_grid_keys_preserve_step_boundaries_cubic_shape_and_rotation_arc() {
    for mode in [
        InterpolationMode::Step,
        InterpolationMode::Linear,
        InterpolationMode::CubicSpline,
    ] {
        let keys: Vec<_> = (0..256)
            .map(|i| {
                let time = i as f32 * 0.037 + (i % 3) as f32 * 0.002;
                kf(time, (i as f32 * 0.7).sin())
            })
            .collect();
        let source = AnimationCurve::new(keys, mode);
        let packed = roundtrip(&source.compressed(0.001).unwrap());
        assert!(packed.is_compressed());
        for key in source.keyframes() {
            for time in [
                key.time.next_down(),
                key.time,
                key.time.next_up(),
                key.time + 0.019,
            ] {
                assert!(
                    source.sample(time).error(packed.sample(time)) <= 0.001,
                    "{mode:?} at {time}"
                );
            }
        }
        let rotation = AnimationCurve::new(
            source
                .keyframes()
                .map(|key| kf(key.time, Quat::from_rotation_y(key.value * 2.5)))
                .collect(),
            mode,
        );
        let packed_rotation = roundtrip(&rotation.compressed(0.001).unwrap());
        for i in 0..4096 {
            let time = (i * 173 % 4096) as f32 * 0.003;
            assert!(rotation.sample(time).error(packed_rotation.sample(time)) <= 0.001);
        }
    }
}
