//! What a progress bar has to show.
//!
//! Work either reports how far along it is or reports only that it is under
//! way, and those are the two things a bar can draw. Which of them an element
//! shows is decided here, from the range and value it holds, so the painter and
//! the semantic tree describe the same bar.

use crate::range::normalize;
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

/// What a bar holding `value` in `min..=max` shows.
///
/// An element the author marked indeterminate shows that whatever else it
/// holds, because a value it was told not to believe is not a fraction. A range
/// that spans nothing fills nothing, which is the same answer a slider gives.
pub fn progress_display(min: f32, max: f32, value: f32, indeterminate: bool) -> ProgressDisplay {
    if indeterminate {
        return ProgressDisplay::Indeterminate;
    }
    let (min, max) = normalize(min, max);
    ProgressDisplay::Determinate(fraction_of_value(min, max, value))
}

#[cfg(test)]
#[path = "tests/progress/mod.rs"]
mod tests;
