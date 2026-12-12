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

/// Parse an authored `step` attribute into the allowed value step (HTML
/// §4.10.5.3.8): `"any"` (ASCII case-insensitive) allows every value and
/// yields `None`; a finite positive number yields `Some(step)`; an omitted,
/// invalid or non-positive step yields `default`, the control's default step.
pub fn parse_step(raw: Option<&str>, default: Option<f32>) -> Option<f32> {
    let Some(raw) = raw.map(str::trim) else {
        return default;
    };
    if raw.eq_ignore_ascii_case("any") {
        return None;
    }
    crate::parse_value(raw).filter(|&step| step > 0.0).or(default)
}

fn normalize_zero(value: f32) -> f32 {
    if value == 0.0 { 0.0 } else { value }
}

/// `raw` clamped into `[min, max]` and moved to the nearest `min + k * step`
/// that is not above `max`; of two equally near, the larger (HTML
/// §4.10.5.1.13, step mismatch). A step longer than the span leaves `min`.
/// Non-finite or non-positive `step` clamps without snapping.
pub fn snap_step(raw: f32, min: f32, max: f32, step: f32) -> f32 {
    let (min, max) = normalize(min, max);
    if !raw.is_finite() {
        return normalize_zero(min);
    }
    let min_f64 = f64::from(min);
    let max_f64 = f64::from(max);
    let clamped = f64::from(raw).clamp(min_f64, max_f64);
    let step_f64 = f64::from(step);
    if !(step_f64.is_finite() && step_f64 > 0.0) {
        return normalize_zero(clamped as f32);
    }
    // `f32` steps such as 0.1 are not exact, so a step that lands within a
    // rounding error past `max` is `max` itself rather than one step over.
    let past_max = |index: f64| min_f64 + index * step_f64 - max_f64 > step_f64 * 1e-6;
    let mut index = ((clamped - min_f64) / step_f64).round();
    if past_max(index) {
        index = ((max_f64 - min_f64) / step_f64).floor();
        if past_max(index) {
            index -= 1.0;
        }
    }
    normalize_zero((min_f64 + index.max(0.0) * step_f64).clamp(min_f64, max_f64) as f32)
}

/// Pointer position mapped straight to a clamped value: `fraction_from_pointer`
/// composed with `value_at_fraction` over the normalized range, optionally
/// snapped to `min + k * step` when a positive finite `step` is set.
pub fn value_from_pointer(
    pointer: f32,
    track_start: f32,
    track_len: f32,
    knob: f32,
    min: f32,
    max: f32,
    step: Option<f32>,
) -> f32 {
    let (min, max) = normalize(min, max);
    let fraction = fraction_from_pointer(pointer, track_start, track_len, knob);
    let raw = value_at_fraction(min, max, fraction);
    match step.filter(|&s| s.is_finite() && s > 0.0) {
        Some(step) => snap_step(raw, min, max, step),
        None => normalize_zero(raw),
    }
}

/// Keyboard step: when a finite positive `step` is present,
/// `Increment`/`Decrement` move +/-`step` and `PageIncrement`/`PageDecrement`
/// move +/-`10 * step`, landing on a step as `snap_step` does; otherwise they
/// move +/-1% and +/-10% of the span. `Home`/`End` jump to the bounds, or to
/// the last step before `max`. `f64` intermediates; the result is clamped into
/// the normalized range and a degenerate span yields `min`.
pub fn step_value(value: f32, min: f32, max: f32, step: Option<f32>, op: StepOp) -> f32 {
    let (min, max) = normalize(min, max);
    let min_f64 = f64::from(min);
    let max_f64 = f64::from(max);
    let span = max_f64 - min_f64;
    if span <= 0.0 {
        return normalize_zero(min);
    }
    let value = if value.is_finite() { f64::from(value) } else { min_f64 };
    let step = step.filter(|&s| s.is_finite() && s > 0.0);
    let (single, page) = match step.map(f64::from) {
        Some(step) => (step, step * 10.0),
        None => (span * 0.01, span * 0.10),
    };
    let stepped = match op {
        StepOp::Increment => value + single,
        StepOp::Decrement => value - single,
        StepOp::PageIncrement => value + page,
        StepOp::PageDecrement => value - page,
        StepOp::Home => min_f64,
        StepOp::End => max_f64,
    };
    let clamped = stepped.clamp(min_f64, max_f64) as f32;
    match step {
        Some(step) => snap_step(clamped, min, max, step),
        None => normalize_zero(clamped),
    }
}

#[cfg(test)]
#[path = "tests/slider/mod.rs"]
mod tests;
