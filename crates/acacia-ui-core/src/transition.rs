//! CSS transitions: when a computed value starts moving, and what it moves.
//!
//! A transition is one [`Segment`] plus the moment it started. Everything
//! about the movement itself - the interpolated value, its pacing, what
//! writing it costs - belongs to `acacia_ui_style::animation`, which every
//! animation shares.

use std::collections::HashMap;

use acacia_ui_style::property::registry;
use acacia_ui_style::ComputedStyle;

pub use acacia_ui_style::animation::{AnimatableValue, Segment};

/// State of an active CSS transition for a single property on a single node.
#[derive(Debug, Clone)]
pub struct TransitionState {
    /// What the transition moves and how, in the one record every animation
    /// hands to the sampler.
    pub segment: Segment,
    /// When the movement began, on the clock the transition tick reads.
    pub start_time_secs: f64,
}

impl TransitionState {
    /// How long this transition has been running at `time_secs`.
    pub fn elapsed(&self, time_secs: f64) -> f32 {
        (time_secs - self.start_time_secs) as f32
    }
}

/// Active transitions for a canvas, keyed by DOM node index.
pub type ActiveTransitions = HashMap<u32, Vec<TransitionState>>;

/// Given old and new styles, start a transition for every interpolating
/// longhand that changed and that the new style declares a transition for.
///
/// Which longhands interpolate, and what value each one moves, comes from the
/// property registry; this function only decides when a move begins.
pub fn detect_transitions(
    old_style: &ComputedStyle,
    new_style: &ComputedStyle,
    existing: &mut Vec<TransitionState>,
    time_secs: f64,
) {
    for row in registry::longhands() {
        let (Some(old_value), Some(new_value)) = (
            row.animatable_value(old_style),
            row.animatable_value(new_style),
        ) else {
            continue;
        };
        if old_value == new_value {
            continue;
        }

        // Only animate what the new style asked to animate.
        let Some(declared) = new_style
            .transition
            .iter()
            .find(|entry| entry.property.matches(row.id()))
        else {
            continue;
        };
        if declared.duration_secs <= 0.0 {
            continue;
        }

        // If there's already an active transition for this property, the
        // value on screen is where the new one starts, so the movement
        // reverses smoothly. That value comes from the same sampler the tick
        // reads, not from a second copy of the interpolation.
        let start = if let Some(pos) = existing
            .iter()
            .position(|active| active.segment.property == row.id())
        {
            let previous = existing.remove(pos);
            previous.segment.value_at(previous.elapsed(time_secs))
        } else {
            old_value
        };

        existing.push(TransitionState {
            segment: Segment {
                property: row.id(),
                start,
                end: new_value,
                duration_secs: declared.duration_secs,
                timing: declared.timing_function,
            },
            start_time_secs: time_secs,
        });
    }
}

#[cfg(test)]
#[path = "tests/transition/mod.rs"]
mod tests;
