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
    for &(min, max, value) in &[
        (0.0f32, 10.0f32, 5.0f32),
        (-1.0, 1.0, 0.25),
        (0.0, 1024.0, 256.0),
    ] {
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
            value_from_pointer(pointer, 10.0, 200.0, 0.0, 0.0, 100.0),
            expected,
            "pointer {pointer}"
        );
    }
}

#[test]
fn value_from_pointer_knob_zero_negative_range() {
    assert_eq!(value_from_pointer(0.0, 0.0, 100.0, 0.0, -1.0, 1.0), -1.0);
    assert_eq!(value_from_pointer(25.0, 0.0, 100.0, 0.0, -1.0, 1.0), -0.5);
    assert_eq!(value_from_pointer(50.0, 0.0, 100.0, 0.0, -1.0, 1.0), 0.0);
    assert_eq!(value_from_pointer(100.0, 0.0, 100.0, 0.0, -1.0, 1.0), 1.0);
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
            value_from_pointer(px, 0.0, 112.0, 12.0, 0.0, 100.0),
            expected,
            "px {px}"
        );
    }
}

#[test]
fn value_from_pointer_degenerate_track_is_min() {
    assert_eq!(value_from_pointer(50.0, 0.0, 12.0, 12.0, 0.0, 100.0), 0.0);
    assert_eq!(value_from_pointer(50.0, 0.0, 10.0, 12.0, 0.0, 100.0), 0.0);
}

#[test]
fn value_from_pointer_inverted_range_is_min() {
    // FlatSlider returns `minimum` when span <= 0.
    assert_eq!(value_from_pointer(56.0, 0.0, 112.0, 12.0, 5.0, 2.0), 5.0);
}

#[test]
fn step_increment_decrement_are_one_percent() {
    assert_eq!(step_value(50.0, 0.0, 100.0, StepOp::Increment), 51.0);
    assert_eq!(step_value(50.0, 0.0, 100.0, StepOp::Decrement), 49.0);
}

#[test]
fn step_page_is_ten_percent() {
    assert_eq!(step_value(50.0, 0.0, 100.0, StepOp::PageIncrement), 60.0);
    assert_eq!(step_value(50.0, 0.0, 100.0, StepOp::PageDecrement), 40.0);
}

#[test]
fn step_home_end_jump_to_bounds() {
    assert_eq!(step_value(50.0, 0.0, 100.0, StepOp::Home), 0.0);
    assert_eq!(step_value(50.0, 0.0, 100.0, StepOp::End), 100.0);
}

#[test]
fn step_clamps_at_both_ends() {
    assert_eq!(step_value(100.0, 0.0, 100.0, StepOp::Increment), 100.0);
    assert_eq!(step_value(95.0, 0.0, 100.0, StepOp::PageIncrement), 100.0);
    assert_eq!(step_value(0.0, 0.0, 100.0, StepOp::Decrement), 0.0);
    assert_eq!(step_value(5.0, 0.0, 100.0, StepOp::PageDecrement), 0.0);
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
        assert_eq!(step_value(3.0, 5.0, 5.0, op), 5.0);
        assert_eq!(step_value(3.0, 5.0, 2.0, op), 5.0);
    }
}
