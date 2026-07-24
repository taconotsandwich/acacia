use crate::range::normalize;

/// Which way `step_value` nudges the current value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepOp {
    Increment,
    Decrement,
    PageIncrement,
    PageDecrement,
    Home,
    End,
}

/// Value at `fraction` across `[min, max]`, clamped into range. `f64`
/// intermediates match the runtime `slider_value_at_fraction`. Expects a
/// normalized range (`min <= max`).
pub fn value_at_fraction(min: f32, max: f32, fraction: f32) -> f32 {
    let min = f64::from(min);
    let max = f64::from(max);
    let fraction = f64::from(fraction.clamp(0.0, 1.0));
    (min + (max - min) * fraction).clamp(min, max) as f32
}

/// Inverse of `value_at_fraction`: the fill fraction of `value` in `[0, 1]`. A
/// degenerate span (`max <= min`) yields `0.0`, matching the runtime
/// `slider_fraction`.
pub fn fraction_of_value(min: f32, max: f32, value: f32) -> f32 {
    if max > min {
        let span = f64::from(max) - f64::from(min);
        ((f64::from(value) - f64::from(min)) / span).clamp(0.0, 1.0) as f32
    } else {
        0.0
    }
}

/// Pointer position mapped to a track fraction in `[0, 1]`. The knob's centre
/// travels `[knob/2, track_len - knob/2]`, so the usable travel is
/// `track_len - knob`; a degenerate track (`track_len <= knob`) yields `0.0`.
/// With `knob = 0` this reduces exactly to the runtime's edge-to-edge map
/// `clamp((pointer - track_start) / track_len, 0, 1)`.
pub fn fraction_from_pointer(pointer: f32, track_start: f32, track_len: f32, knob: f32) -> f32 {
    let travel = track_len - knob;
    if travel <= 0.0 {
        0.0
    } else {
        ((pointer - track_start - knob / 2.0) / travel).clamp(0.0, 1.0)
    }
}

/// Pointer position mapped straight to a clamped value: `fraction_from_pointer`
/// composed with `value_at_fraction` over the normalized range.
pub fn value_from_pointer(
    pointer: f32,
    track_start: f32,
    track_len: f32,
    knob: f32,
    min: f32,
    max: f32,
) -> f32 {
    let (min, max) = normalize(min, max);
    let fraction = fraction_from_pointer(pointer, track_start, track_len, knob);
    value_at_fraction(min, max, fraction)
}

/// Keyboard step: `Increment`/`Decrement` move +/-1% of the span,
/// `PageIncrement`/`PageDecrement` +/-10%, `Home`/`End` jump to the bounds.
/// `f64` intermediates; the result is clamped into the normalized range and a
/// degenerate span yields `min`.
pub fn step_value(value: f32, min: f32, max: f32, op: StepOp) -> f32 {
    let (min, max) = normalize(min, max);
    let min = f64::from(min);
    let max = f64::from(max);
    let span = max - min;
    if span <= 0.0 {
        return min as f32;
    }
    let value = f64::from(value);
    let stepped = match op {
        StepOp::Increment => value + span * 0.01,
        StepOp::Decrement => value - span * 0.01,
        StepOp::PageIncrement => value + span * 0.10,
        StepOp::PageDecrement => value - span * 0.10,
        StepOp::Home => min,
        StepOp::End => max,
    };
    stepped.clamp(min, max) as f32
}

#[cfg(test)]
mod tests {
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
}
