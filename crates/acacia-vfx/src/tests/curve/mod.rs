use acacia_curve::{Curve, CurveKey};
use glam::{Vec2, Vec4};
use proptest::prelude::*;

#[test]
fn empty_curve_returns_default() {
    let c: Curve<f32> = Curve::from_keys(Vec::new()).unwrap();
    assert_eq!(c.sample(0.0), 0.0);
    assert_eq!(c.sample(0.5), 0.0);
    assert_eq!(c.sample(1.0), 0.0);
}

#[test]
fn constant_curve() {
    let c = Curve::constant(3.5f32).unwrap();
    assert_eq!(c.sample(-1.0), 3.5);
    assert_eq!(c.sample(0.0), 3.5);
    assert_eq!(c.sample(0.5), 3.5);
    assert_eq!(c.sample(2.0), 3.5);
}

#[test]
fn interpolates_piecewise_linear_and_clamps_outside() {
    let c = Curve::from_pairs([(0.0, 0.0f32), (0.5, 10.0), (1.0, 2.0)]).unwrap();
    assert_eq!(c.sample(-0.5), 0.0);
    assert_eq!(c.sample(0.0), 0.0);
    assert_eq!(c.sample(0.25), 5.0);
    assert_eq!(c.sample(0.5), 10.0);
    assert_eq!(c.sample(0.75), 6.0);
    assert_eq!(c.sample(1.0), 2.0);
    assert_eq!(c.sample(1.5), 2.0);
}

#[test]
fn duplicate_times_do_not_divide_by_zero() {
    let c = Curve::from_keys(vec![CurveKey::new(0.5, 1.0f32), CurveKey::new(0.5, 3.0)]).unwrap();
    let v = c.sample(0.5);
    assert!(v.is_finite());
}

#[test]
fn unsorted_input_keys_are_sorted() {
    let c = Curve::from_keys(vec![
        CurveKey::new(1.0, 10.0f32),
        CurveKey::new(0.0, 0.0),
        CurveKey::new(0.5, 5.0),
    ])
    .unwrap();
    let ts: Vec<f32> = c.keys().map(|k| k.time).collect();
    assert_eq!(ts, vec![0.0, 0.5, 1.0]);
    assert_eq!(c.sample(0.25), 2.5);
}

#[test]
fn nan_keys_sort_without_panicking() {
    let c = Curve::from_keys(vec![
        CurveKey::new(1.0, 1.0f32),
        CurveKey::new(f32::NAN, 0.5),
        CurveKey::new(0.0, 0.0),
    ])
    .unwrap();
    let ts: Vec<f32> = c.keys().map(|k| k.time).collect();
    assert_eq!(ts.len(), 3);
    assert!(c.sample(0.5).is_finite());
}

#[test]
fn sample_at_nan_or_infinite_time_stays_finite() {
    let c = Curve::from_pairs([(0.0, 1.0f32), (1.0, 2.0)]).unwrap();
    assert!(c.sample(f32::NAN).is_finite());
    assert!(c.sample(f32::INFINITY).is_finite());
    assert!(c.sample(f32::NEG_INFINITY).is_finite());
}

#[test]
fn vector_curve_interpolates_componentwise() {
    let c = Curve::from_pairs([(0.0, Vec2::new(0.0, 10.0)), (1.0, Vec2::new(4.0, 2.0))]).unwrap();
    let mid = c.sample(0.5);
    assert!((mid - Vec2::new(2.0, 6.0)).length() < 1e-6);
}

#[test]
fn color_curve_round_trips_linear_values() {
    let g = Curve::from_pairs([
        (0.0, Vec4::new(1.0, 0.0, 0.0, 1.0)),
        (1.0, Vec4::new(0.0, 0.0, 1.0, 0.0)),
    ])
    .unwrap();
    let mid = g.sample(0.5);
    assert!((mid - Vec4::new(0.5, 0.0, 0.5, 0.5)).length() < 1e-6);

    let empty: Curve<Vec4> = Curve::from_keys(Vec::new()).unwrap();
    assert_eq!(empty.sample(0.5), Vec4::ZERO);
}

proptest! {
    #[test]
    fn sampling_at_a_key_hits_its_value(
        keys in prop::collection::vec((0.0f32..=1.0, -10.0f32..10.0), 1..8)
    ) {
        let mut pairs: Vec<(f32, f32)> = Vec::new();
        for (i, (_, v)) in keys.iter().enumerate() {
            let t = i as f32 / keys.len().max(1) as f32;
            pairs.push((t, *v));
        }
        let curve = Curve::from_pairs(pairs.clone()).unwrap();
        for (t, v) in &pairs {
            prop_assert!((curve.sample(*t) - v).abs() < 1e-3);
        }
    }

    #[test]
    fn sampled_value_lies_within_key_bounds(
        values in prop::collection::vec(-100.0f32..100.0, 1..6),
        t in -0.5f32..1.5,
    ) {
        let mut pairs = Vec::new();
        let last = (values.len() - 1).max(1) as f32;
        for (i, v) in values.iter().enumerate() {
            pairs.push((i as f32 / last, *v));
        }
        let lo = values.iter().copied().fold(f32::INFINITY, f32::min);
        let hi = values.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let curve = Curve::from_pairs(pairs).unwrap();
        let v = curve.sample(t);
        prop_assert!(v >= lo - 1e-3 && v <= hi + 1e-3);
    }
}

#[test]
fn deserialize_sorts_out_of_order_keys() {
    let json = r#"{"keys":[{"time":1.0,"value":4.0},{"time":0.0,"value":0.0},{"time":0.5,"value":1.0}]}"#;
    let curve: Curve<f32> = serde_json::from_str(json).expect("deserialize");
    let times: Vec<f32> = curve.keys().map(|key| key.time).collect();
    assert_eq!(times, vec![0.0, 0.5, 1.0]);
    assert_eq!(curve.sample(0.25), 0.5);
}

#[test]
fn deserialize_rejects_non_finite_key_times() {
    let json = r#"{"keys":[{"time":0.0,"value":0.0},{"time":1e40,"value":1.0}]}"#;
    assert!(serde_json::from_str::<Curve<f32>>(json).is_err());
}
