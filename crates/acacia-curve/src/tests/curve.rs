use alloc::vec;
use alloc::vec::Vec;

use acacia_core::{Vector2, Vector3, Vector4};
use acacia_value::Length;

use crate::{
    Curve, CurveError, CurveExtrapolation, CurveInterpolation, CurveKey, CurveValue, MAX_CURVE_KEYS,
    sample_linear_pairs,
};

/// `x^2 + 1` at `x = 0..=3`. Catmull-Rom reproduces a quadratic, so the middle segment
/// passes through `1.5^2 + 1 = 3.25` at its midpoint.
const RISE: [f32; 4] = [1.0, 2.0, 5.0, 10.0];

fn spline<T: CurveValue>(value: impl Fn(f32) -> T) -> Curve<T> {
    let keys = RISE
        .iter()
        .enumerate()
        .map(|(index, rise)| CurveKey::new(index as f32, value(*rise)))
        .collect();
    Curve::new(keys, CurveInterpolation::CubicSpline).unwrap()
}

#[test]
fn interpolation_modes_decode_from_their_wire_bytes() {
    assert_eq!(
        crate::engine::curve_interpolation_from_u8(0),
        Some(CurveInterpolation::Step)
    );
    assert_eq!(
        crate::engine::curve_interpolation_from_u8(1),
        Some(CurveInterpolation::Linear)
    );
    assert_eq!(
        crate::engine::curve_interpolation_from_u8(2),
        Some(CurveInterpolation::CubicSpline)
    );
    assert_eq!(
        crate::engine::curve_interpolation_from_u8(3),
        Some(CurveInterpolation::CubicHermite)
    );
    assert_eq!(crate::engine::curve_interpolation_from_u8(4), None);
}

#[test]
fn key_iteration_reports_exactly_the_keys_left() {
    let curve = Curve::from_pairs([(0.0, 1.0_f32), (1.0, 2.0), (2.0, 3.0)]).unwrap();
    let mut keys = curve.keys();
    assert_eq!(keys.len(), 3);
    keys.next();
    assert_eq!(keys.size_hint(), (2, Some(2)));
}

#[test]
fn baking_samples_the_function_evenly_and_refuses_bad_counts() {
    let baked = Curve::bake(|t| t * t, 5).unwrap();
    let keys: Vec<_> = baked.keys().map(|key| (key.time, key.value)).collect();
    assert_eq!(
        keys,
        [(0.0, 0.0), (0.25, 0.0625), (0.5, 0.25), (0.75, 0.5625), (1.0, 1.0)]
    );
    assert_eq!(Curve::bake(|t| t, 1).unwrap_err(), CurveError::EmptyKeys);
    assert_eq!(
        Curve::bake(|t| t, MAX_CURVE_KEYS + 1).unwrap_err(),
        CurveError::TooManyKeys
    );
}

#[test]
fn linear_pairs_interpolate_inside_and_clamp_outside() {
    let samples = [(0.0, 0.0), (1.0, 10.0), (2.0, 30.0)];
    assert_eq!(sample_linear_pairs(&samples, 0.5), 5.0);
    assert_eq!(sample_linear_pairs(&samples, 1.5), 20.0);
    assert_eq!(sample_linear_pairs(&samples, -1.0), 0.0);
    assert_eq!(sample_linear_pairs(&samples, 3.0), 30.0);
}

#[test]
fn catmull_rom_splines_reproduce_a_quadratic_rise_in_every_shape() {
    assert_eq!(spline(|rise| rise).sample(1.5), 3.25_f32);
    assert_eq!(spline(f64::from).sample(1.5), 3.25_f64);
    assert_eq!(
        spline(|rise| Vector2::new(rise, -rise)).sample(1.5),
        Vector2::new(3.25, -3.25)
    );
    assert_eq!(
        spline(|rise| Vector3::new(rise, -rise, 2.0 * rise)).sample(1.5),
        Vector3::new(3.25, -3.25, 6.5)
    );
    assert_eq!(
        spline(|rise| Vector4::new(rise, -rise, 2.0 * rise, 0.5 * rise)).sample(1.5),
        Vector4::new(3.25, -3.25, 6.5, 1.625)
    );
    assert_eq!(spline(Length::px).sample(1.5), Length::px(3.25));
}

#[test]
fn hermite_segments_reproduce_a_quadratic_from_its_slopes() {
    // y = x^2 between x = 1 and x = 2, whose slopes there are 2 and 4.
    let scalar = Curve::new(
        vec![
            CurveKey::hermite(1.0, 1.0_f64, 2.0, 2.0),
            CurveKey::hermite(2.0, 4.0, 4.0, 4.0),
        ],
        CurveInterpolation::CubicHermite,
    )
    .unwrap();
    assert_eq!(scalar.sample(1.5), 2.25);

    let length = Curve::new(
        vec![
            CurveKey::hermite(1.0, Length::px(1.0), Length::px(2.0), Length::px(2.0)),
            CurveKey::hermite(2.0, Length::px(4.0), Length::px(4.0), Length::px(4.0)),
        ],
        CurveInterpolation::CubicHermite,
    )
    .unwrap();
    assert_eq!(length.sample(1.5), Length::px(2.25));
}

#[test]
fn a_long_hermite_segment_is_held_to_the_peak_of_its_swing() {
    // Over a span of 100 the tangents scale by 100. Between two zero keys the swing
    // peaks at about 0.96 times the scaled tangent over ten.
    let segment = |tangent: f32| {
        [
            CurveKey::hermite(0.0, 0.0_f32, 0.0, tangent),
            CurveKey::hermite(100.0, 0.0, tangent, 0.0),
        ]
    };
    assert!(Curve::new(segment(f32::MAX / 10.0).to_vec(), CurveInterpolation::CubicHermite).is_ok());
    assert_eq!(
        Curve::new(segment(f32::MAX / 5.0).to_vec(), CurveInterpolation::CubicHermite).unwrap_err(),
        CurveError::HermiteOverflow
    );
}

#[test]
fn a_vec4_key_with_a_nan_lane_is_refused() {
    let keys = vec![CurveKey::new(0.0, Vector4::new(0.0, 0.0, 0.0, f32::NAN))];
    assert_eq!(
        Curve::new(keys, CurveInterpolation::Linear).unwrap_err(),
        CurveError::NonFiniteValue
    );
}

#[test]
fn a_hermite_curve_reports_its_keys_and_the_turn_inside_each_segment() {
    // Leaving zero at slope 4 and arriving back at slope -4 over a span of two, the
    // first segment peaks halfway; the second rises steadily and never turns.
    let curve = Curve::new(
        vec![
            CurveKey::hermite(1.0, 0.0_f32, 0.0, 4.0),
            CurveKey::hermite(3.0, 0.0, -4.0, 1.0),
            CurveKey::hermite(4.0, 1.0, 1.0, 0.0),
        ],
        CurveInterpolation::CubicHermite,
    )
    .unwrap();
    let mut points = Vec::new();
    crate::engine::curve_push_critical_points(&curve, &mut points);
    assert_eq!(points, [1.0, 2.0, 3.0]);

    let [k0, k1, ..] = curve.lossless_keys_internal().unwrap() else {
        unreachable!()
    };
    assert_eq!(crate::engine::hermite_slope(k0, k1, 0.0), 4.0);
    assert_eq!(crate::engine::hermite_slope(k0, k1, 1.0), -4.0);

    let linear = Curve::new(
        curve.lossless_keys_internal().unwrap().to_vec(),
        CurveInterpolation::Linear,
    )
    .unwrap();
    points.clear();
    crate::engine::curve_push_critical_points(&linear, &mut points);
    assert_eq!(points, [1.0, 3.0]);
}

#[test]
fn a_key_says_which_tangents_it_sets() {
    let plain = CurveKey::new(0.0, 1.0_f32);
    assert!(!plain.has_in_tangent() && !plain.has_out_tangent());
    let hermite = CurveKey::hermite(0.0, 1.0_f32, 2.0, 3.0);
    assert!(hermite.has_in_tangent() && hermite.has_out_tangent());
    let leaving = CurveKey {
        in_tangent: None,
        ..hermite
    };
    assert!(!leaving.has_in_tangent() && leaving.has_out_tangent());
}

#[test]
fn building_sorts_the_keys_and_refuses_what_it_cannot_sample() {
    let sorted = Curve::from_pairs([(2.0, 3.0_f32), (0.0, 1.0), (1.0, 2.0)]).unwrap();
    let times: Vec<_> = sorted.keys().map(|key| key.time).collect();
    assert_eq!(times, [0.0, 1.0, 2.0]);
    assert_eq!(sorted.sample(0.5), 1.5);

    let refusal = |pairs: &[(f32, f32)]| Curve::from_pairs(pairs.iter().copied()).unwrap_err();
    assert_eq!(
        refusal(&[(1.0, 0.0), (0.0, 0.0), (1.0, 2.0)]),
        CurveError::DuplicateTime
    );
    assert_eq!(refusal(&[(f32::NAN, 0.0)]), CurveError::NonFiniteTime);
    assert_eq!(refusal(&[(0.0, f32::INFINITY)]), CurveError::NonFiniteValue);
    assert_eq!(Curve::constant(f32::NAN).unwrap_err(), CurveError::NonFiniteValue);

    let empty = Curve::<f32>::new(Vec::new(), CurveInterpolation::Linear).unwrap();
    assert!(empty.is_empty());
    assert_eq!(empty.sample(1.0), 0.0);
}

#[test]
fn a_normalized_curve_sorts_its_keys_and_spans_zero_to_one() {
    let key = |time| CurveKey::new(time, time);
    let normalized = |times: &[f32]| {
        let keys = times.iter().copied().map(key).collect();
        Curve::normalized(keys, CurveInterpolation::Linear)
    };
    assert_eq!(normalized(&[1.0, 0.5, 0.0]).unwrap().sample(0.25), 0.25);
    assert_eq!(normalized(&[0.0]).unwrap_err(), CurveError::EmptyKeys);
    assert_eq!(normalized(&[0.0, 0.5]).unwrap_err(), CurveError::InvalidEndpoints);
    assert_eq!(normalized(&[0.25, 1.0]).unwrap_err(), CurveError::InvalidEndpoints);
}

#[test]
fn a_curve_reports_how_it_continues_past_its_keys() {
    let curve = Curve::constant(1.0_f32).unwrap();
    assert_eq!(curve.interpolation(), CurveInterpolation::Linear);
    assert_eq!(curve.pre_extrapolation(), CurveExtrapolation::Clamp);
    assert_eq!(curve.post_extrapolation(), CurveExtrapolation::Clamp);
    let curve = curve
        .with_pre_extrapolation(CurveExtrapolation::Loop)
        .with_post_extrapolation(CurveExtrapolation::PingPong);
    assert_eq!(curve.pre_extrapolation(), CurveExtrapolation::Loop);
    assert_eq!(curve.post_extrapolation(), CurveExtrapolation::PingPong);
}
