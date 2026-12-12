//! What a progress bar has to show.
//!
//! Work either reports how far along it is or reports only that it is under
//! way, and those are the two things a bar can draw. Which of them an element
//! shows is decided here, from its `max` and optional `value`, so the painter
//! and the semantic tree describe the same bar.

use crate::slider::fraction_of_value;

/// What a progress bar shows right now.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ProgressDisplay {
    /// The work says how far along it is: the filled part of the track, in
    /// `0.0..=1.0`.
    Determinate(f32),
    /// The work is under way and cannot say how far: the whole track stands
    /// for it.
    Indeterminate,
}

/// What a `<progress>` element holding `value` in `0.0..=max` shows.
///
/// Per HTML, a progress bar is indeterminate whenever it has no valid finite
/// `value`; `max` defaults to `1.0` when non-positive or non-finite, and a
/// determinate `value` clamps to `0.0..=max`.
pub fn progress_display(max: f32, value: Option<f32>) -> ProgressDisplay {
    let Some(value) = value.filter(|v| v.is_finite()) else {
        return ProgressDisplay::Indeterminate;
    };
    let effective_max = if max.is_finite() && max > 0.0 { max } else { 1.0 };
    ProgressDisplay::Determinate(fraction_of_value(0.0, effective_max, value))
}

#[cfg(test)]
#[path = "tests/progress/mod.rs"]
mod tests;
