use alloc::vec;
use alloc::vec::Vec;

use acacia_core::Vector2;
use acacia_value::Value;

use crate::{Curve, CurveError, CurveExtrapolation, CurveInterpolation, CurveKey, ValueCurve};

/// A rise from 0 at time 0 to 1 at time 1 that leaves and arrives flat, its handles
/// reaching `out_weight` and `in_weight` of the segment.
fn flat_rise(out_weight: Option<f32>, in_weight: Option<f32>) -> Curve<f32> {
    let mut start = CurveKey::hermite(0.0, 0.0_f32, 0.0, 0.0);
    start.out_weight = out_weight;
    let mut end = CurveKey::hermite(1.0, 1.0, 0.0, 0.0);
    end.in_weight = in_weight;
    crate::engine::curve_from_unchecked_keys(vec![start, end], CurveInterpolation::CubicHermite)
}

#[test]
fn weights_of_a_third_sample_as_the_plain_hermite() {
    let plain = flat_rise(None, None);
    let weighted = flat_rise(Some(1.0 / 3.0), Some(1.0 / 3.0));
    for i in 0..=20 {
        let time = i as f32 / 20.0;
        assert!((plain.sample(time) - weighted.sample(time)).abs() < 1e-6, "{time}");
    }
}

#[test]
fn heavy_handles_move_where_the_segment_reaches_its_middle() {
    // Flat ends make the value axis [0, 0, 1, 1], which passes 0.5 at u = 0.5. The time
    // axis [0, 0.9, 0.9, 1] is there at 0.375 * 0.9 + 0.375 * 0.9 + 0.125 = 0.8.
    let weighted = flat_rise(Some(0.9), Some(0.1));
    assert!((weighted.sample(0.8) - 0.5).abs() < 1e-5);
    let plain = flat_rise(None, None);
    assert!((plain.sample(0.8) - 0.896).abs() < 1e-5);
}

#[test]
fn an_unset_weight_reaches_a_third_of_the_segment() {
    let one_side = flat_rise(Some(0.9), None);
    let both = flat_rise(Some(0.9), Some(1.0 / 3.0));
    for i in 0..=20 {
        let time = i as f32 / 20.0;
        assert!((one_side.sample(time) - both.sample(time)).abs() < 1e-6, "{time}");
    }
}

#[test]
fn a_weighted_segment_still_leaves_and_arrives_along_its_tangents() {
    let keys = vec![
        CurveKey::weighted(0.0, 0.0_f32, 0.0, 3.0, 0.5, 0.8),
        CurveKey::weighted(2.0, 1.0, -2.0, 0.0, 0.7, 0.5),
    ];
    let curve = Curve::new(keys.clone(), CurveInterpolation::CubicHermite)
        .unwrap()
        .with_pre_extrapolation(CurveExtrapolation::Linear)
        .with_post_extrapolation(CurveExtrapolation::Linear);
    assert!((curve.sample(-1.0) + 3.0).abs() < 1e-4);
    assert!((curve.sample(3.0) + 1.0).abs() < 1e-4);
    assert!((crate::engine::hermite_slope(&keys[0], &keys[1], 0.0) - 3.0).abs() < 1e-9);
    assert!((crate::engine::hermite_slope(&keys[0], &keys[1], 1.0) + 2.0).abs() < 1e-9);
}

#[test]
fn the_weighted_slope_matches_the_sampled_values() {
    let keys = vec![
        CurveKey::weighted(1.0, 2.0_f32, 0.0, 4.0, 0.0, 0.7),
        CurveKey::weighted(3.0, -1.0, 1.5, 0.0, 0.2, 0.0),
    ];
    let curve = Curve::new(keys.clone(), CurveInterpolation::CubicHermite).unwrap();
    for fraction in [0.1_f32, 0.3, 0.5, 0.7, 0.9] {
        let time = 1.0 + 2.0 * fraction;
        let step = 1e-3;
        let measured = (f64::from(curve.sample(time + step)) - f64::from(curve.sample(time - step))) / 0.002;
        let slope = crate::engine::hermite_slope(&keys[0], &keys[1], fraction);
        assert!(
            (measured - slope).abs() < 1e-2 * slope.abs().max(1.0),
            "{fraction}: {measured} {slope}"
        );
    }
}

#[test]
fn the_turn_of_a_weighted_segment_is_reported_at_its_time() {
    let curve = Curve::new(
        vec![
            CurveKey::weighted(0.0, 0.0_f32, 0.0, 4.0, 0.0, 0.6),
            CurveKey::weighted(2.0, 0.0, -4.0, 0.0, 0.2, 0.0),
        ],
        CurveInterpolation::CubicHermite,
    )
    .unwrap();
    let mut points = Vec::new();
    crate::engine::curve_push_critical_points(&curve, &mut points);
    let [start, peak] = points[..] else {
        panic!("{points:?}")
    };
    assert_eq!(start, 0.0);
    let peak = peak as f32;
    assert!(curve.sample(peak) >= curve.sample(peak - 0.01));
    assert!(curve.sample(peak) >= curve.sample(peak + 0.01));
}

#[test]
fn weights_shape_every_lane_and_value_shape_alike() {
    let scalar = Curve::new(
        vec![
            CurveKey::weighted(0.0, 0.0_f32, 0.0, 2.0, 0.0, 0.8),
            CurveKey::weighted(1.0, 1.0, -1.0, 0.0, 0.1, 0.0),
        ],
        CurveInterpolation::CubicHermite,
    )
    .unwrap();
    let wide = Curve::new(
        vec![
            CurveKey::weighted(0.0, f64::from(0.0_f32), 0.0, 2.0, 0.0, 0.8),
            CurveKey::weighted(1.0, 1.0, -1.0, 0.0, 0.1, 0.0),
        ],
        CurveInterpolation::CubicHermite,
    )
    .unwrap();
    let vector = Curve::new(
        scalar
            .keys()
            .map(|key| {
                let mut lanes = CurveKey::hermite(
                    key.time,
                    Vector2::splat(key.value),
                    Vector2::splat(key.in_tangent.unwrap()),
                    Vector2::splat(key.out_tangent.unwrap()),
                );
                lanes.in_weight = key.in_weight;
                lanes.out_weight = key.out_weight;
                lanes
            })
            .collect(),
        CurveInterpolation::CubicHermite,
    )
    .unwrap();
    let dynamic: ValueCurve = Curve::new(
        wide.keys()
            .map(|key| {
                let mut value = CurveKey::hermite(
                    key.time,
                    Value::Float(key.value),
                    Value::Float(key.in_tangent.unwrap()),
                    Value::Float(key.out_tangent.unwrap()),
                );
                value.in_weight = key.in_weight;
                value.out_weight = key.out_weight;
                value
            })
            .collect(),
        CurveInterpolation::CubicHermite,
    )
    .unwrap();
    for time in [0.2_f32, 0.5, 0.8] {
        let expected = scalar.sample(time);
        assert!((wide.sample(time) - f64::from(expected)).abs() < 1e-6);
        assert_eq!(vector.sample(time), Vector2::splat(expected));
        assert_eq!(dynamic.sample(time), Value::Float(wide.sample(time)));
    }
}

#[test]
fn strict_curves_refuse_weights_outside_the_segment() {
    for weight in [-0.1, 1.5, f32::NAN, f32::INFINITY] {
        let mut key = CurveKey::hermite(0.0, 0.0_f32, 0.0, 0.0);
        key.out_weight = Some(weight);
        let keys = vec![key, CurveKey::hermite(1.0, 1.0, 0.0, 0.0)];
        assert_eq!(
            Curve::new(keys, CurveInterpolation::CubicHermite).unwrap_err(),
            CurveError::InvalidWeight,
            "{weight}"
        );
    }
    let keys = vec![
        CurveKey::weighted(0.0, 0.0_f32, 0.0, 0.0, 0.0, 1.0),
        CurveKey::weighted(1.0, 1.0, 0.0, 0.0, 0.0, 1.0),
    ];
    assert!(Curve::new(keys, CurveInterpolation::CubicHermite).is_ok());
}

#[test]
fn an_unchecked_curve_holds_its_weights_inside_the_segment() {
    let over = flat_rise(Some(7.0), Some(f32::NAN));
    let held = flat_rise(Some(1.0), None);
    for i in 0..=20 {
        let time = i as f32 / 20.0;
        assert_eq!(over.sample(time), held.sample(time), "{time}");
    }
}

#[test]
fn weights_round_trip_and_are_left_out_when_unset() {
    let curve = flat_rise(Some(0.25), None);
    let json = serde_json::to_string(&curve).unwrap();
    assert!(json.contains("\"out_weight\":0.25"));
    assert!(!json.contains("in_weight"));
    let back: Curve<f32> = serde_json::from_str(&json).unwrap();
    assert_eq!(back, curve);

    let in_order: CurveKey<f32> = serde_json::from_str("[1.0, 2.0, 3.0, 4.0, 0.5, 0.75, null]").unwrap();
    assert_eq!(in_order, CurveKey::weighted(1.0, 2.0, 3.0, 4.0, 0.5, 0.75));

    let refused = json.replace("0.25", "2.0");
    assert!(serde_json::from_str::<Curve<f32>>(&refused).is_err());
}
