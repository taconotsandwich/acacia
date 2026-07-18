use super::*;

#[test]
fn deadzone_axis_below_threshold_returns_zero() {
    let p = Processor::Deadzone(0.2);
    assert_eq!(p.apply(ActionValue::Axis(0.1)), ActionValue::Axis(0.0));
    assert_eq!(p.apply(ActionValue::Axis(-0.1)), ActionValue::Axis(0.0));
}

#[test]
fn deadzone_axis_above_threshold_remaps() {
    let p = Processor::Deadzone(0.2);
    let result = p.apply(ActionValue::Axis(0.6));
    if let ActionValue::Axis(v) = result {
        let expected = (0.6_f32 - 0.2) / (1.0 - 0.2);
        assert!((v - expected).abs() < 1e-6, "got {v}, expected {expected}");
    } else {
        panic!("expected Axis variant");
    }
}

#[test]
fn deadzone_axis_negative_above_threshold_remaps() {
    let p = Processor::Deadzone(0.2);
    let result = p.apply(ActionValue::Axis(-0.6));
    if let ActionValue::Axis(v) = result {
        let expected = -(0.6_f32 - 0.2) / (1.0 - 0.2);
        assert!((v - expected).abs() < 1e-6, "got {v}, expected {expected}");
    } else {
        panic!("expected Axis variant");
    }
}

#[test]
fn deadzone_vector2_below_threshold_returns_zero() {
    let p = Processor::Deadzone(0.3);
    let result = p.apply(ActionValue::Vector2([0.1, 0.1]));
    if let ActionValue::Vector2([x, y]) = result {
        assert!((x).abs() < 1e-6);
        assert!((y).abs() < 1e-6);
    } else {
        panic!("expected Vector2 variant");
    }
}

#[test]
fn deadzone_vector2_above_threshold_scales_radially() {
    let p = Processor::Deadzone(0.2);
    let result = p.apply(ActionValue::Vector2([0.6, 0.0]));
    if let ActionValue::Vector2([x, y]) = result {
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
    assert_eq!(p.apply(ActionValue::Bool(true)), ActionValue::Bool(true));
    assert_eq!(p.apply(ActionValue::Bool(false)), ActionValue::Bool(false));
}

#[test]
fn scale_axis() {
    let p = Processor::Scale(2.0);
    assert_eq!(p.apply(ActionValue::Axis(0.5)), ActionValue::Axis(1.0));
}

#[test]
fn scale_vector2() {
    let p = Processor::Scale(3.0);
    assert_eq!(
        p.apply(ActionValue::Vector2([1.0, 2.0])),
        ActionValue::Vector2([3.0, 6.0])
    );
}

#[test]
fn scale_bool_passes_through() {
    let p = Processor::Scale(10.0);
    assert_eq!(p.apply(ActionValue::Bool(true)), ActionValue::Bool(true));
}

#[test]
fn clamp_axis_within_range_unchanged() {
    let p = Processor::Clamp(1.0);
    assert_eq!(p.apply(ActionValue::Axis(0.5)), ActionValue::Axis(0.5));
}

#[test]
fn clamp_axis_above_max_clamped() {
    let p = Processor::Clamp(1.0);
    assert_eq!(p.apply(ActionValue::Axis(2.0)), ActionValue::Axis(1.0));
    assert_eq!(p.apply(ActionValue::Axis(-2.0)), ActionValue::Axis(-1.0));
}

#[test]
fn clamp_vector2_within_range_unchanged() {
    let p = Processor::Clamp(2.0);
    let result = p.apply(ActionValue::Vector2([1.0, 1.0]));
    assert_eq!(result, ActionValue::Vector2([1.0, 1.0]));
}

#[test]
fn clamp_vector2_magnitude_exceeds_max() {
    let p = Processor::Clamp(1.0);
    let result = p.apply(ActionValue::Vector2([3.0, 4.0]));
    if let ActionValue::Vector2([x, y]) = result {
        let mag = (x * x + y * y).sqrt();
        assert!((mag - 1.0).abs() < 1e-6, "magnitude was {mag}");
    } else {
        panic!("expected Vector2 variant");
    }
}

#[test]
fn threshold_axis_converts_to_bool() {
    let p = Processor::Threshold(0.5);
    assert_eq!(p.apply(ActionValue::Axis(0.6)), ActionValue::Bool(true));
    assert_eq!(p.apply(ActionValue::Axis(0.4)), ActionValue::Bool(false));
    assert_eq!(p.apply(ActionValue::Axis(0.5)), ActionValue::Bool(true));
    assert_eq!(p.apply(ActionValue::Axis(-0.6)), ActionValue::Bool(true));
}

#[test]
fn threshold_vector2_converts_to_bool() {
    let p = Processor::Threshold(0.5);
    assert_eq!(
        p.apply(ActionValue::Vector2([0.4, 0.0])),
        ActionValue::Bool(false)
    );
    assert_eq!(
        p.apply(ActionValue::Vector2([0.6, 0.0])),
        ActionValue::Bool(true)
    );
}

#[test]
fn threshold_bool_passes_through() {
    let p = Processor::Threshold(0.5);
    assert_eq!(p.apply(ActionValue::Bool(true)), ActionValue::Bool(true));
}

#[test]
fn curve_below_first_point_returns_first_y() {
    let p = Processor::Curve(vec![[0.0, 0.0], [0.5, 0.25], [1.0, 1.0]]);
    assert_eq!(p.apply(ActionValue::Axis(-1.0)), ActionValue::Axis(0.0));
}

#[test]
fn curve_above_last_point_returns_last_y() {
    let p = Processor::Curve(vec![[0.0, 0.0], [0.5, 0.25], [1.0, 1.0]]);
    assert_eq!(p.apply(ActionValue::Axis(2.0)), ActionValue::Axis(1.0));
}

#[test]
fn curve_interpolates_between_points() {
    let p = Processor::Curve(vec![[0.0, 0.0], [1.0, 2.0]]);
    if let ActionValue::Axis(v) = p.apply(ActionValue::Axis(0.5)) {
        assert!((v - 1.0).abs() < 1e-6, "got {v}");
    } else {
        panic!("expected Axis variant");
    }
}

#[test]
fn curve_bool_and_vector2_pass_through() {
    let p = Processor::Curve(vec![[0.0, 0.0], [1.0, 1.0]]);
    assert_eq!(p.apply(ActionValue::Bool(true)), ActionValue::Bool(true));
    assert_eq!(
        p.apply(ActionValue::Vector2([0.5, 0.5])),
        ActionValue::Vector2([0.5, 0.5])
    );
}

#[test]
fn apply_chain_applies_in_order() {
    let processors = vec![Processor::Scale(2.0), Processor::Clamp(1.0)];
    let result = apply_chain(&processors, ActionValue::Axis(0.8));
    assert_eq!(result, ActionValue::Axis(1.0));
}

#[test]
fn apply_chain_empty_is_identity() {
    let result = apply_chain(&[], ActionValue::Axis(0.7));
    assert_eq!(result, ActionValue::Axis(0.7));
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
    assert_eq!(
        p,
        Processor::Curve(vec![[0.0, 0.0], [0.5, 0.25], [1.0, 1.0]])
    );
}

#[test]
fn parse_unknown_returns_error() {
    let result = Processor::parse("Frobnicator(1.0)");
    assert!(matches!(
        result,
        Err(ProcessorParseError::UnknownProcessor(_))
    ));
}

#[test]
fn parse_invalid_parameter_returns_error() {
    let result = Processor::parse("Scale(not_a_number)");
    assert!(matches!(
        result,
        Err(ProcessorParseError::InvalidParameter(_))
    ));
}

// --- StickDeadzone tests ---

#[test]
fn stick_deadzone_vector2_below_min_returns_zero() {
    let p = Processor::StickDeadzone {
        min: 0.15,
        max: 0.95,
    };
    let result = p.apply(ActionValue::Vector2([0.1, 0.0]));
    assert_eq!(result, ActionValue::Vector2([0.0, 0.0]));
}

#[test]
fn stick_deadzone_vector2_above_max_normalizes() {
    let p = Processor::StickDeadzone {
        min: 0.15,
        max: 0.95,
    };
    let result = p.apply(ActionValue::Vector2([1.0, 0.0]));
    if let ActionValue::Vector2([x, y]) = result {
        let mag = (x * x + y * y).sqrt();
        assert!((mag - 1.0).abs() < 1e-6, "expected unit length, got {mag}");
    } else {
        panic!("expected Vector2 variant");
    }
}

#[test]
fn stick_deadzone_vector2_in_range_remaps() {
    let p = Processor::StickDeadzone { min: 0.2, max: 1.0 };
    let result = p.apply(ActionValue::Vector2([0.6, 0.0]));
    if let ActionValue::Vector2([x, y]) = result {
        let expected_mag = (0.6 - 0.2) / (1.0 - 0.2);
        assert!(
            (x - expected_mag).abs() < 1e-6,
            "got x={x}, expected {expected_mag}"
        );
        assert!(y.abs() < 1e-6);
    } else {
        panic!("expected Vector2 variant");
    }
}

#[test]
fn stick_deadzone_axis_below_min_returns_zero() {
    let p = Processor::StickDeadzone {
        min: 0.15,
        max: 0.95,
    };
    assert_eq!(p.apply(ActionValue::Axis(0.1)), ActionValue::Axis(0.0));
}

#[test]
fn stick_deadzone_axis_above_max_clamps_to_sign() {
    let p = Processor::StickDeadzone {
        min: 0.15,
        max: 0.95,
    };
    assert_eq!(p.apply(ActionValue::Axis(1.0)), ActionValue::Axis(1.0));
    assert_eq!(p.apply(ActionValue::Axis(-1.0)), ActionValue::Axis(-1.0));
}

#[test]
fn stick_deadzone_axis_in_range_remaps() {
    let p = Processor::StickDeadzone { min: 0.2, max: 1.0 };
    let result = p.apply(ActionValue::Axis(0.6));
    if let ActionValue::Axis(v) = result {
        let expected = (0.6 - 0.2) / (1.0 - 0.2);
        assert!((v - expected).abs() < 1e-6, "got {v}, expected {expected}");
    } else {
        panic!("expected Axis variant");
    }
}

#[test]
fn stick_deadzone_bool_passes_through() {
    let p = Processor::StickDeadzone {
        min: 0.15,
        max: 0.95,
    };
    assert_eq!(p.apply(ActionValue::Bool(true)), ActionValue::Bool(true));
    assert_eq!(p.apply(ActionValue::Bool(false)), ActionValue::Bool(false));
}

// --- Normalize tests ---

#[test]
fn normalize_vector2_normalizes_to_unit() {
    let p = Processor::Normalize;
    let result = p.apply(ActionValue::Vector2([3.0, 4.0]));
    if let ActionValue::Vector2([x, y]) = result {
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
        p.apply(ActionValue::Vector2([0.0, 0.0])),
        ActionValue::Vector2([0.0, 0.0])
    );
}

#[test]
fn normalize_axis_clamps_to_zero_one() {
    let p = Processor::Normalize;
    assert_eq!(p.apply(ActionValue::Axis(0.5)), ActionValue::Axis(0.5));
    assert_eq!(p.apply(ActionValue::Axis(2.0)), ActionValue::Axis(1.0));
    assert_eq!(p.apply(ActionValue::Axis(-0.5)), ActionValue::Axis(0.0));
}

#[test]
fn normalize_bool_passes_through() {
    let p = Processor::Normalize;
    assert_eq!(p.apply(ActionValue::Bool(true)), ActionValue::Bool(true));
    assert_eq!(p.apply(ActionValue::Bool(false)), ActionValue::Bool(false));
}

// --- Invert tests ---

#[test]
fn invert_axis_negates() {
    let p = Processor::Invert;
    assert_eq!(p.apply(ActionValue::Axis(0.5)), ActionValue::Axis(-0.5));
    assert_eq!(p.apply(ActionValue::Axis(-1.0)), ActionValue::Axis(1.0));
    assert_eq!(p.apply(ActionValue::Axis(0.0)), ActionValue::Axis(-0.0));
}

#[test]
fn invert_bool_passes_through() {
    let p = Processor::Invert;
    assert_eq!(p.apply(ActionValue::Bool(true)), ActionValue::Bool(true));
}

#[test]
fn invert_vector2_passes_through() {
    let p = Processor::Invert;
    assert_eq!(
        p.apply(ActionValue::Vector2([1.0, 2.0])),
        ActionValue::Vector2([1.0, 2.0])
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
        p.apply(ActionValue::Vector2([1.0, 2.0])),
        ActionValue::Vector2([-1.0, -2.0])
    );
}

#[test]
fn invert_vector2_x_only() {
    let p = Processor::InvertVector2 {
        invert_x: true,
        invert_y: false,
    };
    assert_eq!(
        p.apply(ActionValue::Vector2([1.0, 2.0])),
        ActionValue::Vector2([-1.0, 2.0])
    );
}

#[test]
fn invert_vector2_y_only() {
    let p = Processor::InvertVector2 {
        invert_x: false,
        invert_y: true,
    };
    assert_eq!(
        p.apply(ActionValue::Vector2([1.0, 2.0])),
        ActionValue::Vector2([1.0, -2.0])
    );
}

#[test]
fn invert_vector2_neither_axis() {
    let p = Processor::InvertVector2 {
        invert_x: false,
        invert_y: false,
    };
    assert_eq!(
        p.apply(ActionValue::Vector2([1.0, 2.0])),
        ActionValue::Vector2([1.0, 2.0])
    );
}

#[test]
fn invert_vector2_bool_passes_through() {
    let p = Processor::InvertVector2 {
        invert_x: true,
        invert_y: true,
    };
    assert_eq!(p.apply(ActionValue::Bool(true)), ActionValue::Bool(true));
}

#[test]
fn invert_vector2_axis_passes_through() {
    let p = Processor::InvertVector2 {
        invert_x: true,
        invert_y: true,
    };
    assert_eq!(p.apply(ActionValue::Axis(0.5)), ActionValue::Axis(0.5));
}

// --- ScaleVector2 tests ---

#[test]
fn scale_vector2_per_axis() {
    let p = Processor::ScaleVector2 { x: 2.0, y: 3.0 };
    assert_eq!(
        p.apply(ActionValue::Vector2([1.0, 2.0])),
        ActionValue::Vector2([2.0, 6.0])
    );
}

#[test]
fn scale_vector2_zero_factors() {
    let p = Processor::ScaleVector2 { x: 0.0, y: 0.0 };
    assert_eq!(
        p.apply(ActionValue::Vector2([5.0, 10.0])),
        ActionValue::Vector2([0.0, 0.0])
    );
}

#[test]
fn scale_vector2_bool_passes_through() {
    let p = Processor::ScaleVector2 { x: 2.0, y: 3.0 };
    assert_eq!(p.apply(ActionValue::Bool(true)), ActionValue::Bool(true));
}

#[test]
fn scale_vector2_axis_passes_through() {
    let p = Processor::ScaleVector2 { x: 2.0, y: 3.0 };
    assert_eq!(p.apply(ActionValue::Axis(0.5)), ActionValue::Axis(0.5));
}

// --- Parse tests for new variants ---

#[test]
fn parse_stick_deadzone() {
    let p = Processor::parse("StickDeadzone(0.15, 0.95)").unwrap();
    assert_eq!(
        p,
        Processor::StickDeadzone {
            min: 0.15,
            max: 0.95
        }
    );
}

#[test]
fn parse_normalize() {
    let p = Processor::parse("Normalize").unwrap();
    assert_eq!(p, Processor::Normalize);
}

#[test]
fn parse_invert() {
    let p = Processor::parse("Invert").unwrap();
    assert_eq!(p, Processor::Invert);
}

#[test]
fn parse_invert_vector2() {
    let p = Processor::parse("InvertVector2(true, false)").unwrap();
    assert_eq!(
        p,
        Processor::InvertVector2 {
            invert_x: true,
            invert_y: false
        }
    );
}

#[test]
fn parse_scale_vector2() {
    let p = Processor::parse("ScaleVector2(2.0, 1.5)").unwrap();
    assert_eq!(p, Processor::ScaleVector2 { x: 2.0, y: 1.5 });
}

#[test]
fn parse_normalize_no_parens_needed() {
    let result = Processor::parse("Normalize");
    assert!(result.is_ok());
}

#[test]
fn parse_invert_no_parens_needed() {
    let result = Processor::parse("Invert");
    assert!(result.is_ok());
}

#[test]
fn parse_stick_deadzone_invalid_params() {
    let result = Processor::parse("StickDeadzone(0.15)");
    assert!(matches!(
        result,
        Err(ProcessorParseError::InvalidParameter(_))
    ));
}

#[test]
fn parse_invert_vector2_invalid_params() {
    let result = Processor::parse("InvertVector2(yes, no)");
    assert!(matches!(
        result,
        Err(ProcessorParseError::InvalidParameter(_))
    ));
}
