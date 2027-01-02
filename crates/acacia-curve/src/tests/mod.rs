use alloc::vec;
use core::f32::consts::FRAC_PI_2;

use acacia_core::{Color, Quaternion, Vector2, Vector3, Vector4};
use acacia_value::{Length, Value};
use proptest::prelude::*;

use crate::{Curve, CurveError, CurveInterpolation, CurveKey, Ease, EaseDirection, StepPosition, ValueCurve};

mod asset;
mod curve;
mod derivative;
mod ease;
mod extrapolation;
mod sampling;
mod segment;
mod segment_hint;
mod slope;
mod weights;

#[test]
fn all_penner_and_spring_endpoints_match() {
    for &ease in Ease::BUILT_IN_ALL {
        assert!((ease.evaluate(0.0) - 0.0).abs() < 1e-6, "{ease:?} at 0");
        assert!((ease.evaluate(1.0) - 1.0).abs() < 1e-6, "{ease:?} at 1");
        let wire = crate::engine::ease_to_wire(ease);
        assert_eq!(crate::engine::ease_from_wire(wire), Ok(ease));
    }
}

#[test]
fn quint_and_circ_penner_functions_match_analytic_values() {
    assert!((Ease::InQuint.evaluate(0.5) - 0.03125).abs() < 1e-6);
    assert!((Ease::OutQuint.evaluate(0.5) - 0.96875).abs() < 1e-6);
    assert!((Ease::InOutQuint.evaluate(0.25) - 16.0 * 0.25_f32.powi(5)).abs() < 1e-6);
    assert!((Ease::InOutQuint.evaluate(0.5) - 0.5).abs() < 1e-6);
    assert!((Ease::InCirc.evaluate(0.0) - 0.0).abs() < 1e-6);
    assert!((Ease::OutCirc.evaluate(1.0) - 1.0).abs() < 1e-6);
    assert!((Ease::InCirc.evaluate(0.6) - 0.2).abs() < 1e-6);
    assert!((Ease::OutCirc.evaluate(0.4) - 0.8).abs() < 1e-6);
    assert!((Ease::InOutCirc.evaluate(0.5) - 0.5).abs() < 1e-6);
}

#[test]
fn css_timing_keywords_are_cubic_bezier_presets() {
    assert_eq!(
        Ease::CSS_EASE,
        Ease::CubicBezier {
            x1: 0.25,
            y1: 0.1,
            x2: 0.25,
            y2: 1.0
        }
    );
    assert_eq!(
        Ease::EASE_IN,
        Ease::CubicBezier {
            x1: 0.42,
            y1: 0.0,
            x2: 1.0,
            y2: 1.0
        }
    );
    assert_eq!(
        Ease::EASE_OUT,
        Ease::CubicBezier {
            x1: 0.0,
            y1: 0.0,
            x2: 0.58,
            y2: 1.0
        }
    );
    assert_eq!(
        Ease::EASE_IN_OUT,
        Ease::CubicBezier {
            x1: 0.42,
            y1: 0.0,
            x2: 0.58,
            y2: 1.0
        }
    );
    assert_eq!(Ease::from_name("ease"), Some(Ease::CSS_EASE));
    assert_eq!(Ease::from_name("ease-in"), Some(Ease::EASE_IN));
    assert_eq!(Ease::from_name("ease-out"), Some(Ease::EASE_OUT));
    assert_eq!(Ease::from_name("ease-in-out"), Some(Ease::EASE_IN_OUT));
    assert_eq!(Ease::from_name("linear"), Some(Ease::Linear));
    assert_eq!(Ease::from_name("in_out_sine"), Some(Ease::InOutSine));
    assert_eq!(Ease::from_name(" InOutSine"), None);
}

#[test]
fn ease_validation_rejects_bad_parameters() {
    assert_eq!(Ease::cubic_bezier(1.5, 0.0, 0.5, 1.0), Err(CurveError::InvalidBezierX));
    assert_eq!(Ease::cubic_bezier(0.0, 0.0, -0.1, 1.0), Err(CurveError::InvalidBezierX));
    assert_eq!(
        Ease::cubic_bezier(f32::NAN, 0.0, 0.5, 1.0),
        Err(CurveError::NonFiniteValue)
    );
    assert_eq!(Ease::steps(0, StepPosition::JumpEnd), Err(CurveError::InvalidStepCount));
    assert_eq!(
        Ease::steps(1, StepPosition::JumpNone),
        Err(CurveError::InvalidStepCount)
    );
    assert!(Ease::steps(2, StepPosition::JumpNone).is_ok());
    assert_eq!(Ease::in_back(-0.1), Err(CurveError::NegativeOvershoot));
    assert_eq!(Ease::in_elastic(0.0, 0.3), Err(CurveError::InvalidAmplitude));
    assert_eq!(Ease::in_elastic(1.0, 0.0), Err(CurveError::InvalidPeriod));
    assert_eq!(Ease::Linear.try_evaluate(f32::NAN), Err(CurveError::NonFiniteTime));
}

#[test]
fn steps_evaluation_matches_css_positions() {
    let end = Ease::steps(4, StepPosition::JumpEnd).unwrap();
    assert!((end.evaluate(0.0) - 0.0).abs() < 1e-6);
    assert!((end.evaluate(0.24) - 0.0).abs() < 1e-6);
    assert!((end.evaluate(0.25) - 0.25).abs() < 1e-6);
    assert!((end.evaluate(1.0) - 1.0).abs() < 1e-6);

    let start = Ease::steps(4, StepPosition::JumpStart).unwrap();
    assert!((start.evaluate(0.0) - 0.25).abs() < 1e-6);
    assert!((start.evaluate(0.75) - 1.0).abs() < 1e-6);

    let none = Ease::steps(3, StepPosition::JumpNone).unwrap();
    assert!((none.evaluate(0.0) - 0.0).abs() < 1e-6);
    assert!((none.evaluate(0.4) - 0.5).abs() < 1e-6);
    assert!((none.evaluate(1.0) - 1.0).abs() < 1e-6);

    let both = Ease::steps(2, StepPosition::JumpBoth).unwrap();
    assert!((both.evaluate(0.0) - (1.0 / 3.0)).abs() < 1e-6);
    assert!((both.evaluate(0.6) - (2.0 / 3.0)).abs() < 1e-6);
    assert!((both.evaluate(1.0) - 1.0).abs() < 1e-6);
}

#[test]
fn hermite_and_per_key_ease_curves_evaluate_and_validate() {
    let hermite = Curve::normalized(
        vec![
            CurveKey::hermite(0.0, 0.0_f32, 0.0, 0.0),
            CurveKey::hermite(0.25, 0.0625, 0.5, 0.5),
            CurveKey::hermite(1.0, 1.0, 2.0, 2.0),
        ],
        CurveInterpolation::CubicHermite,
    )
    .unwrap();
    assert!((hermite.sample(0.5) - 0.25).abs() < 1e-6);
    assert!((hermite.sample(0.125) - 0.015625).abs() < 1e-6);

    assert_eq!(
        Curve::normalized(
            vec![
                CurveKey::hermite(0.0, f32::MAX, f32::MAX, f32::MAX),
                CurveKey::hermite(1.0, f32::MAX, -f32::MAX, -f32::MAX),
            ],
            CurveInterpolation::CubicHermite,
        )
        .unwrap_err(),
        CurveError::HermiteOverflow
    );

    let per_key = Curve::from_keys(vec![
        CurveKey::with_ease(0.0, 0.0_f32, Ease::InQuad),
        CurveKey::new(1.0, 10.0),
    ])
    .unwrap();
    assert!((per_key.sample(0.5) - 2.5).abs() < 1e-6);
}

#[test]
fn value_curve_interpolates_every_shape_through_acacia_value() {
    let float_curve = ValueCurve::from_pairs([(0.0, Value::from_f32(0.0)), (1.0, Value::from_f32(10.0))]).unwrap();
    assert_eq!(float_curve.sample(0.25), Value::Float(2.5));

    let color_curve =
        ValueCurve::from_pairs([(0.0, Value::Color(Color::BLACK)), (1.0, Value::Color(Color::WHITE))]).unwrap();
    let mid_color = color_curve.sample(0.5);
    assert_eq!(
        mid_color,
        Value::Color(Color::from_linear(
            Color::BLACK.to_linear().lerp(Color::WHITE.to_linear(), 0.5)
        ))
    );

    let len_curve = ValueCurve::from_pairs([
        (0.0, Value::Length(Length::px(10.0))),
        (1.0, Value::Length(Length::px(30.0))),
    ])
    .unwrap();
    assert_eq!(len_curve.sample(0.5), Value::Length(Length::px(20.0)));

    let discrete_curve = ValueCurve::from_pairs([(0.0, Value::Int(1)), (1.0, Value::Int(2))]).unwrap();
    assert_eq!(discrete_curve.sample(0.49), Value::Int(1));
    assert_eq!(discrete_curve.sample(0.5), Value::Int(2));
}

#[test]
fn catmull_rom_and_quaternion_slerp_match_contract() {
    let a = Quaternion::IDENTITY;
    let b = -Quaternion::create_from_axis_angle(Vector3::UNIT_Y, FRAC_PI_2);
    let q_curve = Curve::new(
        vec![CurveKey::new(0.0, a), CurveKey::new(1.0, b)],
        CurveInterpolation::CubicSpline,
    )
    .unwrap();
    let expected = a.slerp(Quaternion::create_from_axis_angle(Vector3::UNIT_Y, FRAC_PI_2), 0.5);
    assert!(q_curve.sample(0.5).dot(expected).abs() > 0.999);

    let v_curve = Curve::new(
        vec![
            CurveKey::new(0.0, Vector2::ZERO),
            CurveKey::new(1.0, Vector2::new(2.0, 4.0)),
            CurveKey::new(2.0, Vector2::new(4.0, 0.0)),
        ],
        CurveInterpolation::CubicSpline,
    )
    .unwrap();
    assert!((v_curve.sample(0.0) - Vector2::ZERO).length() < 1e-6);
    assert!((v_curve.sample(1.0) - Vector2::new(2.0, 4.0)).length() < 1e-6);
}

#[test]
fn serde_round_trip_and_invalid_deserialization() {
    let curve = Curve::from_pairs([(1.0, Vector3::ONE), (0.0, Vector3::ZERO), (0.5, Vector3::UNIT_X)]).unwrap();
    let json = serde_json::to_string(&curve).unwrap();
    let roundtrip: Curve<Vector3> = serde_json::from_str(&json).unwrap();
    assert_eq!(roundtrip.lossless_keys_internal().unwrap()[0].time, 0.0);
    assert_eq!(roundtrip, curve);

    let toml_text = r#"
keys = [
    { time = 1.0, value = 2.0 },
    { time = 0.0, value = 1.0 },
]
"#;
    let parsed: Curve<f32> = toml::from_str(toml_text).unwrap();
    assert_eq!(parsed.sample(0.5), 1.5);

    let non_finite = r#"{"keys":[{"time":0.0,"value":0.0},{"time":1e40,"value":1.0}]}"#;
    assert!(serde_json::from_str::<Curve<f32>>(non_finite).is_err());

    let shared_time = r#"{"keys":[{"time":1.0,"value":0.0},{"time":0.0,"value":2.0},{"time":1.0,"value":1.0}]}"#;
    let refused = serde_json::from_str::<Curve<f32>>(shared_time).unwrap_err();
    assert!(
        refused.to_string().contains("two curve keys share one time: 1"),
        "{refused}"
    );

    let wired = Curve::from_keys(vec![
        CurveKey::with_ease(0.0, Vector4::ZERO, Ease::EASE_IN_OUT),
        CurveKey::new(1.0, Vector4::ONE),
    ])
    .unwrap();
    let round_wired: Curve<Vector4> = serde_json::from_str(&serde_json::to_string(&wired).unwrap()).unwrap();
    assert_eq!(round_wired, wired);
}

proptest! {
    #[test]
    fn ease_wire_roundtrip(
        tag in 0u32..32,
        dir in 0u32..3,
        overshoot in 0.0f32..10.0,
        amp in 0.1f32..10.0,
        period in 0.05f32..5.0,
        x1 in 0.0f32..=1.0,
        y1 in -2.0f32..2.0,
        x2 in 0.0f32..=1.0,
        y2 in -2.0f32..2.0,
        count in 2u32..32,
        pos in 0u32..4,
    ) {
        let dir = EaseDirection::from_u32(dir).unwrap();
        let pos = StepPosition::from_u32(pos).unwrap();
        let cases = [
            Ease::from_built_in_index(tag as u8).unwrap(),
            Ease::back(dir, overshoot).unwrap(),
            Ease::elastic(dir, amp, period).unwrap(),
            Ease::cubic_bezier(x1, y1, x2, y2).unwrap(),
            Ease::steps(count, pos).unwrap(),
        ];
        for ease in cases {
            prop_assert_eq!(crate::engine::ease_from_wire(crate::engine::ease_to_wire(ease)), Ok(ease));
        }
    }
}
