use super::*;
#[test]
fn value_at_fraction_endpoints_and_midpoint() {
    assert_eq!(value_at_fraction(0.0, 100.0, 0.0), 0.0);
    assert_eq!(value_at_fraction(0.0, 100.0, 0.5), 50.0);
    assert_eq!(value_at_fraction(0.0, 100.0, 1.0), 100.0);
    assert_eq!(value_at_fraction(-1.0, 1.0, 0.25), -0.5);
}

#[test]
fn value_at_fraction_clamps_fraction() {
    assert_eq!(value_at_fraction(0.0, 10.0, -2.0), 0.0);
    assert_eq!(value_at_fraction(0.0, 10.0, 5.0), 10.0);
}

#[test]
fn value_at_fraction_degenerate_span_is_min() {
    assert_eq!(value_at_fraction(4.0, 4.0, 0.3), 4.0);
}

#[test]
fn fraction_of_value_degenerate_span_is_zero() {
    assert_eq!(fraction_of_value(5.0, 5.0, 5.0), 0.0);
    assert_eq!(fraction_of_value(5.0, 2.0, 3.0), 0.0);
}

#[test]
fn fraction_of_value_out_of_range_clamps() {
    assert_eq!(fraction_of_value(0.0, 10.0, -3.0), 0.0);
    assert_eq!(fraction_of_value(0.0, 10.0, 30.0), 1.0);
}

#[test]
fn fraction_value_round_trips() {
    for &(min, max, value) in &[(0.0f32, 10.0f32, 5.0f32), (-1.0, 1.0, 0.25), (0.0, 1024.0, 256.0)] {
        let f = fraction_of_value(min, max, value);
        assert_eq!(value_at_fraction(min, max, f), value);
    }
}

#[test]
fn fraction_value_round_trips_extreme_magnitude() {
    let (min, max) = (0.0f32, 1e30f32);
    let f = fraction_of_value(min, max, max);
    assert_eq!(f, 1.0);
    assert_eq!(value_at_fraction(min, max, f), max);
}

// knob = 0 reproduces the runtime edge-to-edge map exactly. Track spans
// pointer [10, 210]; values hand-computed as (pointer-10)/200 * 100.
#[test]
fn value_from_pointer_knob_zero_golden() {
    let cases = [
        (5.0f32, 0.0f32), // before start -> clamps to min
        (10.0, 0.0),      // exact start
        (60.0, 25.0),     // quarter
        (110.0, 50.0),    // exact centre
        (160.0, 75.0),    // three-quarter
        (210.0, 100.0),   // exact end
        (300.0, 100.0),   // past end -> clamps to max
    ];
    for &(pointer, expected) in &cases {
        assert_eq!(
            value_from_pointer(pointer, 10.0, 200.0, 0.0, 0.0, 100.0, None),
            expected,
            "pointer {pointer}"
        );
    }
}

#[test]
fn value_from_pointer_knob_zero_negative_range() {
    assert_eq!(value_from_pointer(0.0, 0.0, 100.0, 0.0, -1.0, 1.0, None), -1.0);
    assert_eq!(value_from_pointer(25.0, 0.0, 100.0, 0.0, -1.0, 1.0, None), -0.5);
    assert_eq!(value_from_pointer(50.0, 0.0, 100.0, 0.0, -1.0, 1.0, None), 0.0);
    assert_eq!(value_from_pointer(100.0, 0.0, 100.0, 0.0, -1.0, 1.0, None), 1.0);
}

// knob = 12 reproduces FlatSlider's knob-inset map. width = 112 so
// travel = 100; values hand-computed as clamp((px-6)/100,0,1) * 100.
#[test]
fn value_from_pointer_knob_twelve_golden() {
    let cases = [
        (0.0f32, 0.0f32), // before knob-half -> clamps to min
        (6.0, 0.0),       // knob-half: fraction start
        (31.0, 25.0),     // quarter travel
        (56.0, 50.0),     // exact centre of travel
        (81.0, 75.0),     // three-quarter travel
        (106.0, 100.0),   // width - knob-half: fraction end
        (112.0, 100.0),   // full width -> clamps to max
        (200.0, 100.0),   // past end -> clamps to max
    ];
    for &(px, expected) in &cases {
        assert_eq!(
            value_from_pointer(px, 0.0, 112.0, 12.0, 0.0, 100.0, None),
            expected,
            "px {px}"
        );
    }
}

#[test]
fn value_from_pointer_degenerate_track_is_min() {
    assert_eq!(value_from_pointer(50.0, 0.0, 12.0, 12.0, 0.0, 100.0, None), 0.0);
    assert_eq!(value_from_pointer(50.0, 0.0, 10.0, 12.0, 0.0, 100.0, None), 0.0);
}

#[test]
fn value_from_pointer_inverted_range_is_min() {
    // FlatSlider returns `minimum` when span <= 0.
    assert_eq!(value_from_pointer(56.0, 0.0, 112.0, 12.0, 5.0, 2.0, None), 5.0);
}

#[test]
fn step_increment_decrement_are_one_percent() {
    assert_eq!(step_value(50.0, 0.0, 100.0, None, StepOp::Increment), 51.0);
    assert_eq!(step_value(50.0, 0.0, 100.0, None, StepOp::Decrement), 49.0);
}

#[test]
fn step_page_is_ten_percent() {
    assert_eq!(step_value(50.0, 0.0, 100.0, None, StepOp::PageIncrement), 60.0);
    assert_eq!(step_value(50.0, 0.0, 100.0, None, StepOp::PageDecrement), 40.0);
}

#[test]
fn step_home_end_jump_to_bounds() {
    assert_eq!(step_value(50.0, 0.0, 100.0, None, StepOp::Home), 0.0);
    assert_eq!(step_value(50.0, 0.0, 100.0, None, StepOp::End), 100.0);
}

#[test]
fn step_clamps_at_both_ends() {
    assert_eq!(step_value(100.0, 0.0, 100.0, None, StepOp::Increment), 100.0);
    assert_eq!(step_value(95.0, 0.0, 100.0, None, StepOp::PageIncrement), 100.0);
    assert_eq!(step_value(0.0, 0.0, 100.0, None, StepOp::Decrement), 0.0);
    assert_eq!(step_value(5.0, 0.0, 100.0, None, StepOp::PageDecrement), 0.0);
}

#[test]
fn step_degenerate_span_is_min() {
    for op in [
        StepOp::Increment,
        StepOp::Decrement,
        StepOp::PageIncrement,
        StepOp::PageDecrement,
        StepOp::Home,
        StepOp::End,
    ] {
        assert_eq!(step_value(3.0, 5.0, 5.0, None, op), 5.0);
        assert_eq!(step_value(3.0, 5.0, 2.0, None, op), 5.0);
    }
}

#[test]
fn parse_step_handles_positive_numbers_any_and_invalid() {
    assert_eq!(parse_step(None), None);
    assert_eq!(parse_step(Some("")), None);
    assert_eq!(parse_step(Some("any")), None);
    assert_eq!(parse_step(Some(" ANY ")), None);
    assert_eq!(parse_step(Some("0")), None);
    assert_eq!(parse_step(Some("-2")), None);
    assert_eq!(parse_step(Some("NaN")), None);
    assert_eq!(parse_step(Some("inf")), None);
    assert_eq!(parse_step(Some("0.5")), Some(0.5));
    assert_eq!(parse_step(Some(" 10 ")), Some(10.0));
}

#[test]
fn value_from_pointer_and_keys_honor_explicit_step() {
    assert_eq!(value_from_pointer(24.0, 0.0, 100.0, 0.0, 0.0, 100.0, Some(10.0)), 20.0);
    assert_eq!(value_from_pointer(25.0, 0.0, 100.0, 0.0, 0.0, 100.0, Some(10.0)), 30.0);
    assert_eq!(value_from_pointer(96.0, 0.0, 100.0, 0.0, 0.0, 15.0, Some(10.0)), 10.0);
    assert_eq!(value_from_pointer(100.0, 0.0, 100.0, 0.0, 0.0, 15.0, Some(10.0)), 15.0);
    assert_eq!(value_from_pointer(35.0, 0.0, 100.0, 0.0, -10.0, 10.0, Some(5.0)), -5.0);

    assert_eq!(step_value(10.0, 0.0, 100.0, Some(10.0), StepOp::Increment), 20.0);
    assert_eq!(step_value(10.0, 0.0, 100.0, Some(10.0), StepOp::Decrement), 0.0);
    assert_eq!(step_value(10.0, 0.0, 100.0, Some(2.5), StepOp::PageIncrement), 35.0);
    assert_eq!(step_value(10.0, 0.0, 100.0, Some(2.5), StepOp::PageDecrement), 0.0);
    assert_eq!(step_value(95.0, 0.0, 100.0, Some(10.0), StepOp::Increment), 100.0);
    assert_eq!(step_value(50.0, 0.0, 100.0, Some(10.0), StepOp::Home), 0.0);
    assert_eq!(step_value(50.0, 0.0, 100.0, Some(10.0), StepOp::End), 100.0);
}

/// A step that is not positive is no step at all, for the keyboard and the
/// pointer alike: the keys still move by a share of the span, and a pointer
/// lands where it would on an unstepped slider, even one that lands nowhere.
#[test]
fn a_step_that_is_not_positive_is_no_step() {
    assert_eq!(step_value(50.0, 0.0, 100.0, Some(0.0), StepOp::Increment), 51.0);
    let ops = [
        StepOp::Increment,
        StepOp::Decrement,
        StepOp::PageIncrement,
        StepOp::PageDecrement,
        StepOp::Home,
        StepOp::End,
    ];
    for step in [0.0, -5.0] {
        for op in ops {
            assert_eq!(
                step_value(37.0, 0.0, 100.0, Some(step), op),
                step_value(37.0, 0.0, 100.0, None, op),
                "step {step}, {op:?}"
            );
        }
        for pointer in [-10.0, 0.0, 37.3, 100.0, 250.0, f32::NAN] {
            assert_eq!(
                value_from_pointer(pointer, 0.0, 100.0, 0.0, 0.0, 100.0, Some(step)).to_bits(),
                value_from_pointer(pointer, 0.0, 100.0, 0.0, 0.0, 100.0, None).to_bits(),
                "step {step}, pointer {pointer}"
            );
        }
    }
}
