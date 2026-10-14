use super::*;
use proptest::prelude::*;

#[test]
fn empty_curve_returns_default() {
    let c: Curve<f32> = Curve::from_pairs(std::iter::empty());
    assert!(c.is_empty());
    assert_eq!(c.sample(0.5), 0.0);
    let v: Curve<Vec3> = Curve::from_pairs(std::iter::empty());
    assert_eq!(v.sample(0.5), Vec3::ZERO);
}

#[test]
fn constant_curve() {
    let c = Curve::constant(2.5_f32);
    assert_eq!(c.sample(0.0), 2.5);
    assert_eq!(c.sample(0.5), 2.5);
    assert_eq!(c.sample(1.0), 2.5);
}

#[test]
fn sampling_at_keys_returns_key_values() {
    let c = Curve::from_pairs([(0.0, 0.0_f32), (0.5, 10.0), (1.0, 20.0)]);
    assert_eq!(c.sample(0.0), 0.0);
    assert_eq!(c.sample(0.5), 10.0);
    assert_eq!(c.sample(1.0), 20.0);
}

#[test]
fn sampling_between_keys_interpolates() {
    let c = Curve::from_pairs([(0.0, 0.0_f32), (1.0, 10.0)]);
    assert!((c.sample(0.25) - 2.5).abs() < 1e-6);
    assert!((c.sample(0.5) - 5.0).abs() < 1e-6);
    assert!((c.sample(0.75) - 7.5).abs() < 1e-6);
}

#[test]
fn clamps_outside_range() {
    let c = Curve::from_pairs([(0.25, 3.0_f32), (0.75, 9.0)]);
    // Before first key -> first value.
    assert_eq!(c.sample(-1.0), 3.0);
    assert_eq!(c.sample(0.0), 3.0);
    // After last key -> last value.
    assert_eq!(c.sample(2.0), 9.0);
    assert_eq!(c.sample(1.0), 9.0);
}

#[test]
fn from_pairs_sorts_unsorted_input() {
    let c = Curve::from_pairs([(1.0, 20.0_f32), (0.0, 0.0), (0.5, 10.0)]);
    let ts: Vec<f32> = c.keys().iter().map(|k| k.t).collect();
    assert_eq!(ts, vec![0.0, 0.5, 1.0]);
    assert_eq!(c.sample(0.5), 10.0);
}

#[test]
fn sort_keys_is_nan_safe_and_deterministic() {
    // `sort_keys` (via `from_pairs`) must not panic when a key time is NaN
    // and must keep every key. With the old `partial_cmp(...).unwrap_or`
    // comparator a NaN makes the order non-total (and can panic under some
    // std sorts); `total_cmp` defines a total order, so the finite keys
    // stay sorted ascending and the NaN sorts to one end.
    let c = Curve::from_pairs([(1.0, 20.0_f32), (f32::NAN, 99.0), (0.0, 0.0), (0.5, 10.0)]);
    let ts: Vec<f32> = c.keys().iter().map(|k| k.t).collect();
    assert_eq!(ts.len(), 4, "no keys dropped");
    // The finite times, in resulting order, are ascending.
    let finite: Vec<f32> = ts.into_iter().filter(|t| t.is_finite()).collect();
    assert_eq!(finite, vec![0.0, 0.5, 1.0], "finite keys stay sorted");
}

#[test]
fn binary_search_path_many_keys() {
    // 8 keys forces the binary-search branch (> 4).
    let pairs: Vec<(f32, f32)> = (0..8).map(|i| (i as f32 / 7.0, i as f32)).collect();
    let c = Curve::from_pairs(pairs);
    // Exact keys.
    for i in 0..8 {
        let t = i as f32 / 7.0;
        assert!((c.sample(t) - i as f32).abs() < 1e-4);
    }
    // Midpoint between key 2 and 3.
    let mid_t = (2.0 / 7.0 + 3.0 / 7.0) / 2.0;
    assert!((c.sample(mid_t) - 2.5).abs() < 1e-4);
}

#[test]
fn vector_curve_interpolates_componentwise() {
    let c = Curve::from_pairs([
        (0.0, Vec3::new(0.0, 0.0, 0.0)),
        (1.0, Vec3::new(2.0, 4.0, 6.0)),
    ]);
    let mid = c.sample(0.5);
    assert!(mid.abs_diff_eq(Vec3::new(1.0, 2.0, 3.0), 1e-6));
}

#[test]
fn gradient_behaves_like_curve() {
    let g = Gradient::from_pairs([
        (0.0, Vec4::new(0.0, 0.0, 0.0, 1.0)),
        (1.0, Vec4::new(1.0, 1.0, 1.0, 1.0)),
    ]);
    let mid = g.sample(0.5);
    assert!(mid.abs_diff_eq(Vec4::new(0.5, 0.5, 0.5, 1.0), 1e-6));
    let empty: Gradient<Vec4> = Gradient::from_keys(Vec::new());
    assert_eq!(empty.sample(0.3), Vec4::ZERO);
}

#[test]
fn serde_round_trip() {
    let c = Curve::from_pairs([(0.0, 1.0_f32), (1.0, 2.0)]);
    let json = serde_json::to_string(&c).expect("serialize");
    let back: Curve<f32> = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(c, back);
}

proptest! {
    /// Sampling exactly at a key returns that key's value (for distinct
    /// strictly-increasing times).
    #[test]
    fn sample_at_key_returns_value(
        values in proptest::collection::vec(-100.0f32..100.0, 1..8),
    ) {
        let pairs: Vec<(f32, f32)> = values
            .iter()
            .enumerate()
            .map(|(i, &v)| (i as f32 / (values.len().max(1)) as f32, v))
            .collect();
        let curve = Curve::from_pairs(pairs.clone());
        for (t, v) in &pairs {
            prop_assert!((curve.sample(*t) - v).abs() < 1e-3);
        }
    }

    /// For a monotonically increasing key set, an in-between sample lies
    /// between the bracketing key values, and out-of-range clamps.
    #[test]
    fn monotonic_interpolation_stays_in_bounds(
        start in -50.0f32..0.0,
        step in 0.1f32..50.0,
        t in 0.0f32..1.0,
    ) {
        // Four increasing keys at t = 0, 1/3, 2/3, 1.
        let pairs = [
            (0.0, start),
            (1.0 / 3.0, start + step),
            (2.0 / 3.0, start + 2.0 * step),
            (1.0, start + 3.0 * step),
        ];
        let curve = Curve::from_pairs(pairs);
        let v = curve.sample(t);
        let lo = start;
        let hi = start + 3.0 * step;
        prop_assert!(v >= lo - 1e-3 && v <= hi + 1e-3);
        // Clamping behavior.
        prop_assert!((curve.sample(-1.0) - lo).abs() < 1e-3);
        prop_assert!((curve.sample(2.0) - hi).abs() < 1e-3);
    }
}

#[test]
fn deserialize_sorts_out_of_order_keys() {
    // A hand-edited document may list keys in any order; sampling must match
    // the sorted curve rather than interpolate across a backwards span.
    let json = r#"{"keys":[{"t":1.0,"value":4.0},{"t":0.0,"value":0.0},{"t":0.5,"value":1.0}]}"#;
    let curve: Curve<f32> = serde_json::from_str(json).expect("deserialize");
    let times: Vec<f32> = curve.keys().iter().map(|key| key.t).collect();
    assert_eq!(times, vec![0.0, 0.5, 1.0]);
    assert_eq!(curve.sample(0.25), 0.5);

    let gradient: Gradient<f32> = serde_json::from_str(json).expect("deserialize");
    let times: Vec<f32> = gradient.keys().iter().map(|key| key.t).collect();
    assert_eq!(times, vec![0.0, 0.5, 1.0]);
}

#[test]
fn deserialize_rejects_non_finite_key_times() {
    // 1e40 overflows f32 to infinity: not a point on a normalized lifetime.
    let json = r#"{"keys":[{"t":0.0,"value":0.0},{"t":1e40,"value":1.0}]}"#;
    assert!(serde_json::from_str::<Curve<f32>>(json).is_err());
    assert!(serde_json::from_str::<Gradient<f32>>(json).is_err());
}
