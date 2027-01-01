use super::*;
use acacia_core::{Vector2, Vector3};

fn curve(points: &[(f32, f32)]) -> Processor {
    Processor::Curve(Curve::from_pairs(points.iter().copied()).unwrap())
}

#[test]
fn deadzone_axis_below_threshold_returns_zero() {
    let p = Processor::Deadzone(0.2);
    assert_eq!(p.apply(InputValue::Axis(0.1), 0.125), InputValue::Axis(0.0));
    assert_eq!(p.apply(InputValue::Axis(-0.1), 0.125), InputValue::Axis(0.0));
}

#[test]
fn deadzone_axis_above_threshold_remaps() {
    let p = Processor::Deadzone(0.2);
    let result = p.apply(InputValue::Axis(0.6), 0.125);
    if let InputValue::Axis(v) = result {
        let expected = (0.6_f32 - 0.2) / (1.0 - 0.2);
        assert!((v - expected).abs() < 1e-6, "got {v}, expected {expected}");
    } else {
        panic!("expected Axis variant");
    }
}

#[test]
fn deadzone_axis_negative_above_threshold_remaps() {
    let p = Processor::Deadzone(0.2);
    let result = p.apply(InputValue::Axis(-0.6), 0.125);
    if let InputValue::Axis(v) = result {
        let expected = -(0.6_f32 - 0.2) / (1.0 - 0.2);
        assert!((v - expected).abs() < 1e-6, "got {v}, expected {expected}");
    } else {
        panic!("expected Axis variant");
    }
}

#[test]
fn deadzone_vector2_below_threshold_returns_zero() {
    let p = Processor::Deadzone(0.3);
    let result = p.apply(InputValue::Vector2(Vector2::new(0.1, 0.1)), 0.125);
    if let InputValue::Vector2(Vector2 { x, y }) = result {
        assert!((x).abs() < 1e-6);
        assert!((y).abs() < 1e-6);
    } else {
        panic!("expected Vector2 variant");
    }
}

#[test]
fn deadzone_vector2_above_threshold_scales_radially() {
    let p = Processor::Deadzone(0.2);
    let result = p.apply(InputValue::Vector2(Vector2::new(0.6, 0.0)), 0.125);
    if let InputValue::Vector2(Vector2 { x, y }) = result {
        let mag = x * x + y * y;
        assert!(mag > 0.0);
        assert!((y).abs() < 1e-6);
    } else {
        panic!("expected Vector2 variant");
    }
}

#[test]
fn deadzone_bool_passes_through() {
    let p = Processor::Deadzone(0.5);
    assert_eq!(p.apply(InputValue::Button(true), 0.125), InputValue::Button(true));
    assert_eq!(p.apply(InputValue::Button(false), 0.125), InputValue::Button(false));
}

#[test]
fn scale_axis() {
    let p = Processor::Scale(2.0);
    assert_eq!(p.apply(InputValue::Axis(0.5), 0.125), InputValue::Axis(1.0));
}

#[test]
fn scale_vector2() {
    let p = Processor::Scale(3.0);
    assert_eq!(
        p.apply(InputValue::Vector2(Vector2::new(1.0, 2.0)), 0.125),
        InputValue::Vector2(Vector2::new(3.0, 6.0))
    );
}

#[test]
fn scale_bool_passes_through() {
    let p = Processor::Scale(10.0);
    assert_eq!(p.apply(InputValue::Button(true), 0.125), InputValue::Button(true));
}

#[test]
fn clamp_axis_within_range_unchanged() {
    let p = Processor::Clamp(1.0);
    assert_eq!(p.apply(InputValue::Axis(0.5), 0.125), InputValue::Axis(0.5));
}

#[test]
fn clamp_axis_above_max_clamped() {
    let p = Processor::Clamp(1.0);
    assert_eq!(p.apply(InputValue::Axis(2.0), 0.125), InputValue::Axis(1.0));
    assert_eq!(p.apply(InputValue::Axis(-2.0), 0.125), InputValue::Axis(-1.0));
}

#[test]
fn clamp_vector2_within_range_unchanged() {
    let p = Processor::Clamp(2.0);
    let result = p.apply(InputValue::Vector2(Vector2::new(1.0, 1.0)), 0.125);
    assert_eq!(result, InputValue::Vector2(Vector2::new(1.0, 1.0)));
}

#[test]
fn clamp_vector2_magnitude_exceeds_max() {
    let p = Processor::Clamp(1.0);
    let result = p.apply(InputValue::Vector2(Vector2::new(3.0, 4.0)), 0.125);
    if let InputValue::Vector2(Vector2 { x, y }) = result {
        let mag = (x * x + y * y).sqrt();
        assert!((mag - 1.0).abs() < 1e-6, "magnitude was {mag}");
    } else {
        panic!("expected Vector2 variant");
    }
}

#[test]
fn threshold_axis_converts_to_bool() {
    let p = Processor::Threshold(0.5);
    assert_eq!(p.apply(InputValue::Axis(0.6), 0.125), InputValue::Button(true));
    assert_eq!(p.apply(InputValue::Axis(0.4), 0.125), InputValue::Button(false));
    assert_eq!(p.apply(InputValue::Axis(0.5), 0.125), InputValue::Button(true));
    assert_eq!(p.apply(InputValue::Axis(-0.6), 0.125), InputValue::Button(true));
}

#[test]
fn threshold_vector2_converts_to_bool() {
    let p = Processor::Threshold(0.5);
    assert_eq!(
        p.apply(InputValue::Vector2(Vector2::new(0.4, 0.0)), 0.125),
        InputValue::Button(false)
    );
    assert_eq!(
        p.apply(InputValue::Vector2(Vector2::new(0.6, 0.0)), 0.125),
        InputValue::Button(true)
    );
}

#[test]
fn threshold_bool_passes_through() {
    let p = Processor::Threshold(0.5);
    assert_eq!(p.apply(InputValue::Button(true), 0.125), InputValue::Button(true));
}

#[test]
fn curve_below_first_point_returns_first_y() {
    let p = curve(&[(0.0, 0.0), (0.5, 0.25), (1.0, 1.0)]);
    assert_eq!(p.apply(InputValue::Axis(-1.0), 0.125), InputValue::Axis(0.0));
}

#[test]
fn curve_above_last_point_returns_last_y() {
    let p = curve(&[(0.0, 0.0), (0.5, 0.25), (1.0, 1.0)]);
    assert_eq!(p.apply(InputValue::Axis(2.0), 0.125), InputValue::Axis(1.0));
}

#[test]
fn curve_interpolates_between_points() {
    let p = curve(&[(0.0, 0.0), (1.0, 2.0)]);
    if let InputValue::Axis(v) = p.apply(InputValue::Axis(0.5), 0.125) {
        assert!((v - 1.0).abs() < 1e-6, "got {v}");
    } else {
        panic!("expected Axis variant");
    }
}

#[test]
fn curve_bool_and_vector2_pass_through() {
    let p = curve(&[(0.0, 0.0), (1.0, 1.0)]);
    assert_eq!(p.apply(InputValue::Button(true), 0.125), InputValue::Button(true));
    assert_eq!(
        p.apply(InputValue::Vector2(Vector2::new(0.5, 0.5)), 0.125),
        InputValue::Vector2(Vector2::new(0.5, 0.5))
    );
}

#[test]
fn apply_chain_applies_in_order() {
    let processors = vec![Processor::Scale(2.0), Processor::Clamp(1.0)];
    let result = apply_chain(&processors, InputValue::Axis(0.8), 0.125);
    assert_eq!(result, InputValue::Axis(1.0));
}

#[test]
fn apply_chain_empty_is_identity() {
    let result = apply_chain(&[], InputValue::Axis(0.7), 0.125);
    assert_eq!(result, InputValue::Axis(0.7));
}

#[test]
fn parse_deadzone() {
    let p = Processor::parse("Deadzone(0.15)").unwrap();
    assert_eq!(p, Processor::Deadzone(0.15));
}

#[test]
fn parse_scale() {
    let p = Processor::parse("Scale(2.0)").unwrap();
    assert_eq!(p, Processor::Scale(2.0));
}

#[test]
fn parse_clamp() {
    let p = Processor::parse("Clamp(1.0)").unwrap();
    assert_eq!(p, Processor::Clamp(1.0));
}

#[test]
fn parse_threshold() {
    let p = Processor::parse("Threshold(0.5)").unwrap();
    assert_eq!(p, Processor::Threshold(0.5));
}

#[test]
fn parse_curve() {
    let p = Processor::parse("Curve(0.0:0.0, 0.5:0.25, 1.0:1.0)").unwrap();
    assert_eq!(p, curve(&[(0.0, 0.0), (0.5, 0.25), (1.0, 1.0)]));
}

#[test]
fn parse_curve_sorts_its_keys() {
    let p = Processor::parse("Curve(1:1, 0:0)").unwrap();
    assert_eq!(p, curve(&[(0.0, 0.0), (1.0, 1.0)]));
}

#[test]
fn parse_curve_refuses_an_empty_or_non_finite_curve() {
    for text in ["Curve()", "Curve(0:NaN)", "Curve(inf:0)", "Curve(0)"] {
        assert!(
            matches!(Processor::parse(text), Err(ProcessorParseError::InvalidParameter(_))),
            "{text} parsed"
        );
    }
}

#[test]
fn curve_samples_the_engine_curve_with_its_interpolation() {
    let keys = vec![
        acacia_curve::CurveKey::hermite(0.0, 0.0, 0.0, 0.0),
        acacia_curve::CurveKey::hermite(1.0, 1.0, 0.0, 0.0),
    ];
    let response = Curve::new(keys, acacia_curve::CurveInterpolation::CubicHermite).unwrap();
    let expected = response.sample(0.25);
    let p = Processor::Curve(response);
    assert_eq!(p.apply(InputValue::Axis(0.25), 0.125), InputValue::Axis(expected));
    assert!(expected < 0.25, "a flat-tangent curve eases in: {expected}");
}

#[test]
fn an_empty_curve_passes_the_axis_through() {
    let p = Processor::Curve(Curve::default());
    assert_eq!(p.apply(InputValue::Axis(0.7), 0.125), InputValue::Axis(0.7));
}

#[test]
fn parse_unknown_returns_error() {
    let result = Processor::parse("Frobnicator(1.0)");
    assert!(matches!(result, Err(ProcessorParseError::UnknownProcessor(_))));
}

#[test]
fn parse_invalid_parameter_returns_error() {
    let result = Processor::parse("Scale(not_a_number)");
    assert!(matches!(result, Err(ProcessorParseError::InvalidParameter(_))));
}

// --- StickDeadzone tests ---

#[test]
fn stick_deadzone_vector2_below_min_returns_zero() {
    let p = Processor::StickDeadzone { min: 0.15, max: 0.95 };
    let result = p.apply(InputValue::Vector2(Vector2::new(0.1, 0.0)), 0.125);
    assert_eq!(result, InputValue::Vector2(Vector2::ZERO));
}

#[test]
fn stick_deadzone_vector2_above_max_normalizes() {
    let p = Processor::StickDeadzone { min: 0.15, max: 0.95 };
    let result = p.apply(InputValue::Vector2(Vector2::new(1.0, 0.0)), 0.125);
    if let InputValue::Vector2(Vector2 { x, y }) = result {
        let mag = (x * x + y * y).sqrt();
        assert!((mag - 1.0).abs() < 1e-6, "expected unit length, got {mag}");
    } else {
        panic!("expected Vector2 variant");
    }
}

#[test]
fn stick_deadzone_vector2_in_range_remaps() {
    let p = Processor::StickDeadzone { min: 0.2, max: 1.0 };
    let result = p.apply(InputValue::Vector2(Vector2::new(0.6, 0.0)), 0.125);
    if let InputValue::Vector2(Vector2 { x, y }) = result {
        let expected_mag = (0.6 - 0.2) / (1.0 - 0.2);
        assert!((x - expected_mag).abs() < 1e-6, "got x={x}, expected {expected_mag}");
        assert!(y.abs() < 1e-6);
    } else {
        panic!("expected Vector2 variant");
    }
}

#[test]
fn stick_deadzone_axis_below_min_returns_zero() {
    let p = Processor::StickDeadzone { min: 0.15, max: 0.95 };
    assert_eq!(p.apply(InputValue::Axis(0.1), 0.125), InputValue::Axis(0.0));
}

#[test]
fn stick_deadzone_axis_above_max_clamps_to_sign() {
    let p = Processor::StickDeadzone { min: 0.15, max: 0.95 };
    assert_eq!(p.apply(InputValue::Axis(1.0), 0.125), InputValue::Axis(1.0));
    assert_eq!(p.apply(InputValue::Axis(-1.0), 0.125), InputValue::Axis(-1.0));
}

#[test]
fn stick_deadzone_axis_in_range_remaps() {
    let p = Processor::StickDeadzone { min: 0.2, max: 1.0 };
    let result = p.apply(InputValue::Axis(0.6), 0.125);
    if let InputValue::Axis(v) = result {
        let expected = (0.6 - 0.2) / (1.0 - 0.2);
        assert!((v - expected).abs() < 1e-6, "got {v}, expected {expected}");
    } else {
        panic!("expected Axis variant");
    }
}

#[test]
fn stick_deadzone_bool_passes_through() {
    let p = Processor::StickDeadzone { min: 0.15, max: 0.95 };
    assert_eq!(p.apply(InputValue::Button(true), 0.125), InputValue::Button(true));
    assert_eq!(p.apply(InputValue::Button(false), 0.125), InputValue::Button(false));
}

// --- Normalize tests ---

#[test]
fn normalize_vector2_normalizes_to_unit() {
    let p = Processor::Normalize;
    let result = p.apply(InputValue::Vector2(Vector2::new(3.0, 4.0)), 0.125);
    if let InputValue::Vector2(Vector2 { x, y }) = result {
        let mag = (x * x + y * y).sqrt();
        assert!((mag - 1.0).abs() < 1e-6, "expected unit length, got {mag}");
        assert!((x - 0.6).abs() < 1e-6, "expected x=0.6, got {x}");
        assert!((y - 0.8).abs() < 1e-6, "expected y=0.8, got {y}");
    } else {
        panic!("expected Vector2 variant");
    }
}

#[test]
fn normalize_vector2_zero_passes_through() {
    let p = Processor::Normalize;
    assert_eq!(
        p.apply(InputValue::Vector2(Vector2::ZERO), 0.125),
        InputValue::Vector2(Vector2::ZERO)
    );
}

#[test]
fn normalize_axis_clamps_to_zero_one() {
    let p = Processor::Normalize;
    assert_eq!(p.apply(InputValue::Axis(0.5), 0.125), InputValue::Axis(0.5));
    assert_eq!(p.apply(InputValue::Axis(2.0), 0.125), InputValue::Axis(1.0));
    assert_eq!(p.apply(InputValue::Axis(-0.5), 0.125), InputValue::Axis(0.0));
}

#[test]
fn normalize_bool_passes_through() {
    let p = Processor::Normalize;
    assert_eq!(p.apply(InputValue::Button(true), 0.125), InputValue::Button(true));
    assert_eq!(p.apply(InputValue::Button(false), 0.125), InputValue::Button(false));
}

// --- Invert tests ---

#[test]
fn invert_axis_negates() {
    let p = Processor::Invert;
    assert_eq!(p.apply(InputValue::Axis(0.5), 0.125), InputValue::Axis(-0.5));
    assert_eq!(p.apply(InputValue::Axis(-1.0), 0.125), InputValue::Axis(1.0));
    assert_eq!(p.apply(InputValue::Axis(0.0), 0.125), InputValue::Axis(-0.0));
}

#[test]
fn invert_bool_passes_through() {
    let p = Processor::Invert;
    assert_eq!(p.apply(InputValue::Button(true), 0.125), InputValue::Button(true));
}

#[test]
fn invert_vector2_passes_through() {
    let p = Processor::Invert;
    assert_eq!(
        p.apply(InputValue::Vector2(Vector2::new(1.0, 2.0)), 0.125),
        InputValue::Vector2(Vector2::new(1.0, 2.0))
    );
}

// --- InvertVector2 tests ---

#[test]
fn invert_vector2_both_axes() {
    let p = Processor::InvertVector2 {
        invert_x: true,
        invert_y: true,
    };
    assert_eq!(
        p.apply(InputValue::Vector2(Vector2::new(1.0, 2.0)), 0.125),
        InputValue::Vector2(Vector2::new(-1.0, -2.0))
    );
}

#[test]
fn invert_vector2_x_only() {
    let p = Processor::InvertVector2 {
        invert_x: true,
        invert_y: false,
    };
    assert_eq!(
        p.apply(InputValue::Vector2(Vector2::new(1.0, 2.0)), 0.125),
        InputValue::Vector2(Vector2::new(-1.0, 2.0))
    );
}

#[test]
fn invert_vector2_y_only() {
    let p = Processor::InvertVector2 {
        invert_x: false,
        invert_y: true,
    };
    assert_eq!(
        p.apply(InputValue::Vector2(Vector2::new(1.0, 2.0)), 0.125),
        InputValue::Vector2(Vector2::new(1.0, -2.0))
    );
}

#[test]
fn invert_vector2_neither_axis() {
    let p = Processor::InvertVector2 {
        invert_x: false,
        invert_y: false,
    };
    assert_eq!(
        p.apply(InputValue::Vector2(Vector2::new(1.0, 2.0)), 0.125),
        InputValue::Vector2(Vector2::new(1.0, 2.0))
    );
}

#[test]
fn invert_vector2_bool_passes_through() {
    let p = Processor::InvertVector2 {
        invert_x: true,
        invert_y: true,
    };
    assert_eq!(p.apply(InputValue::Button(true), 0.125), InputValue::Button(true));
}

#[test]
fn invert_vector2_axis_passes_through() {
    let p = Processor::InvertVector2 {
        invert_x: true,
        invert_y: true,
    };
    assert_eq!(p.apply(InputValue::Axis(0.5), 0.125), InputValue::Axis(0.5));
}

// --- ScaleVector2 tests ---

#[test]
fn scale_vector2_per_axis() {
    let p = Processor::ScaleVector2 { x: 2.0, y: 3.0 };
    assert_eq!(
        p.apply(InputValue::Vector2(Vector2::new(1.0, 2.0)), 0.125),
        InputValue::Vector2(Vector2::new(2.0, 6.0))
    );
}

#[test]
fn scale_vector2_zero_factors() {
    let p = Processor::ScaleVector2 { x: 0.0, y: 0.0 };
    assert_eq!(
        p.apply(InputValue::Vector2(Vector2::new(5.0, 10.0)), 0.125),
        InputValue::Vector2(Vector2::ZERO)
    );
}

#[test]
fn scale_vector2_bool_passes_through() {
    let p = Processor::ScaleVector2 { x: 2.0, y: 3.0 };
    assert_eq!(p.apply(InputValue::Button(true), 0.125), InputValue::Button(true));
}

#[test]
fn scale_vector2_axis_passes_through() {
    let p = Processor::ScaleVector2 { x: 2.0, y: 3.0 };
    assert_eq!(p.apply(InputValue::Axis(0.5), 0.125), InputValue::Axis(0.5));
}

include!("parse_variants.rs");

#[test]
fn deadzone_remaps_three_dimensional_magnitude() {
    assert_eq!(
        Processor::Deadzone(0.5).apply(InputValue::Vector3(Vector3::new(0.0, 0.0, 0.75)), 0.125),
        InputValue::Vector3(Vector3::new(0.0, 0.0, 0.5)),
    );
}

#[test]
fn threshold_uses_the_length_of_each_vector_axis() {
    for value in [[0.75, 0.0, 0.0], [0.0, 0.75, 0.0], [0.0, 0.0, 0.75]] {
        assert_eq!(
            Processor::Threshold(0.5).apply(InputValue::Vector3(Vector3::from_array(value)), 0.125),
            InputValue::Button(true),
        );
    }
    assert_eq!(
        Processor::Threshold(0.5).apply(InputValue::Vector3(Vector3::new(0.25, 0.0, 0.0)), 0.125),
        InputValue::Button(false),
    );
}

#[test]
fn normalize_three_dimensional_vector_divides_by_magnitude() {
    for axis in 0..3 {
        let mut value = [0.0; 3];
        value[axis] = 2.0;
        let mut normalized = [0.0; 3];
        normalized[axis] = 1.0;
        assert_eq!(
            Processor::Normalize.apply(InputValue::Vector3(Vector3::from_array(value)), 0.125),
            InputValue::Vector3(Vector3::from_array(normalized)),
        );
    }
}
