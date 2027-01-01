use acacia_core::engine::ToGlam;
use alloc::vec;
use core::f32::consts::FRAC_PI_2;

use acacia_core::{Color, Quaternion, Vector3, Vector4};
use acacia_value::{Length, Value};

use crate::{Curve, CurveExtrapolation, CurveInterpolation, CurveKey, Ease};

/// The line `2 * t` keyed at `t = 0` and `t = 2`.
fn ramp(pre: CurveExtrapolation, post: CurveExtrapolation) -> Curve<f32> {
    Curve::new(
        vec![CurveKey::new(0.0, 0.0_f32), CurveKey::new(2.0, 4.0)],
        CurveInterpolation::Linear,
    )
    .unwrap()
    .with_pre_extrapolation(pre)
    .with_post_extrapolation(post)
}

#[test]
fn a_ramp_changes_at_its_slope_inside_its_keys_and_holds_still_past_them() {
    let held = ramp(CurveExtrapolation::Clamp, CurveExtrapolation::Clamp);
    assert_eq!(held.sample_derivative(1.0), 2.0);
    assert_eq!(held.sample_derivative(-1.0), 0.0);
    assert_eq!(held.sample_derivative(3.0), 0.0);
}

#[test]
fn each_extrapolation_carries_its_slope_past_the_keys() {
    let line = ramp(CurveExtrapolation::Linear, CurveExtrapolation::Linear);
    assert_eq!(line.sample_derivative(-5.0), 2.0);
    assert_eq!(line.sample_derivative(9.0), 2.0);
    let repeat = ramp(CurveExtrapolation::Loop, CurveExtrapolation::LoopWithOffset);
    assert_eq!(repeat.sample_derivative(-1.0), 2.0);
    assert_eq!(repeat.sample_derivative(5.0), 2.0);
    let bounce = ramp(CurveExtrapolation::PingPong, CurveExtrapolation::PingPong);
    assert_eq!(bounce.sample_derivative(3.0), -2.0);
    assert_eq!(bounce.sample_derivative(5.0), 2.0);
    assert_eq!(bounce.sample_derivative(-1.0), -2.0);
}

#[test]
fn the_derivative_matches_the_sampled_values_for_every_interpolation() {
    let mut eased = CurveKey::hermite(0.0, 0.0_f32, 1.0, 4.0);
    eased.ease = Some(Ease::InOutQuad);
    let keys = vec![
        eased,
        CurveKey::weighted(1.0, 2.0, -1.0, 0.5, 0.2, 0.7),
        CurveKey::hermite(2.5, 1.0, 3.0, -2.0),
        CurveKey::hermite(3.0, 5.0, 0.25, 1.0),
    ];
    for interpolation in [
        CurveInterpolation::Linear,
        CurveInterpolation::CubicSpline,
        CurveInterpolation::CubicHermite,
    ] {
        let curve = Curve::new(keys.clone(), interpolation).unwrap();
        for time in [0.2_f32, 0.45, 0.8, 1.3, 2.1, 2.7] {
            let step = 1e-3;
            let measured = (f64::from(curve.sample(time + step)) - f64::from(curve.sample(time - step))) / 0.002;
            let rate = f64::from(curve.sample_derivative(time));
            assert!(
                (measured - rate).abs() < 2e-2 * rate.abs().max(1.0),
                "{interpolation:?} at {time}: {measured} {rate}"
            );
        }
    }
}

#[test]
fn steps_single_keys_and_unreadable_times_do_not_change() {
    let stepped = Curve::new(
        vec![CurveKey::new(0.0, 1.0_f32), CurveKey::new(1.0, 3.0)],
        CurveInterpolation::Step,
    )
    .unwrap();
    assert_eq!(stepped.sample_derivative(0.5), 0.0);
    let single = Curve::new(vec![CurveKey::new(1.0, 7.0_f32)], CurveInterpolation::Linear).unwrap();
    assert_eq!(single.sample_derivative(1.0), 0.0);
    let empty = Curve::<f32>::new(vec![], CurveInterpolation::Linear).unwrap();
    assert_eq!(empty.sample_derivative(0.0), 0.0);
    let line = ramp(CurveExtrapolation::Linear, CurveExtrapolation::Linear);
    assert_eq!(line.sample_derivative(f32::NAN), 0.0);
    assert_eq!(line.sample_derivative(f32::INFINITY), 0.0);
}

#[test]
fn a_rotation_reports_its_angular_velocity() {
    let curve = Curve::new(
        vec![
            CurveKey::new(0.0, Quaternion::IDENTITY),
            CurveKey::new(2.0, Quaternion::create_from_axis_angle(Vector3::UNIT_Z, FRAC_PI_2)),
        ],
        CurveInterpolation::Linear,
    )
    .unwrap();
    let velocity = curve.sample_derivative(1.0);
    assert!((velocity - Vector3::new(0.0, 0.0, FRAC_PI_2 / 2.0)).length() < 1e-6);
}

#[test]
fn a_color_reports_the_change_of_its_linear_light_channels() {
    let curve = Curve::new(
        vec![CurveKey::new(0.0, Color::BLACK), CurveKey::new(2.0, Color::RED)],
        CurveInterpolation::Linear,
    )
    .unwrap();
    let expected = (Color::RED.to_linear() - Color::BLACK.to_linear()) / 2.0;
    assert!((curve.sample_derivative(0.5).to_glam() - expected.to_glam()).length() < 1e-6);
    assert_eq!(curve.sample_derivative(3.0), Vector4::ZERO);
}

#[test]
fn lengths_and_values_report_rates_in_their_own_shape() {
    let lengths = Curve::new(
        vec![CurveKey::new(0.0, Length::px(0.0)), CurveKey::new(4.0, Length::px(8.0))],
        CurveInterpolation::Linear,
    )
    .unwrap();
    assert_eq!(lengths.sample_derivative(1.0), Length::px(2.0));
    let values = Curve::new(
        vec![
            CurveKey::new(0.0, Value::Float(0.0)),
            CurveKey::new(4.0, Value::Float(8.0)),
        ],
        CurveInterpolation::Linear,
    )
    .unwrap();
    assert_eq!(values.sample_derivative(1.0), Value::Float(2.0));
}

#[test]
fn a_stepped_color_curve_is_a_gradient_of_bands() {
    let bands = Curve::new(
        vec![
            CurveKey::new(0.0, Color::RED),
            CurveKey::new(0.5, Color::GREEN),
            CurveKey::new(1.0, Color::BLUE),
        ],
        CurveInterpolation::Step,
    )
    .unwrap();
    assert_eq!(bands.sample(0.25), Color::RED);
    assert_eq!(bands.sample(0.5), Color::GREEN);
    assert_eq!(bands.sample(0.99), Color::GREEN);
    assert_eq!(bands.sample(1.0), Color::BLUE);
    assert_eq!(bands.sample(2.0), Color::BLUE);

    let blend = Curve::new(
        bands.lossless_keys_internal().unwrap().to_vec(),
        CurveInterpolation::Linear,
    )
    .unwrap();
    let halfway = Color::from_linear((Color::RED.to_linear() + Color::GREEN.to_linear()) / 2.0);
    let sampled = blend.sample(0.25);
    assert!((sampled.to_linear() - halfway.to_linear()).length() < 1e-6);
}
