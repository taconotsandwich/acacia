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
#[path = "tests/slider/mod.rs"]
mod tests;
