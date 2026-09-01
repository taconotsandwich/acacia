use std::collections::HashMap;

use acacia_ui_style::property::registry;
use acacia_ui_style::property::TimingFunction;
use acacia_ui_style::{ComputedStyle, UiPropertyId};

pub use acacia_ui_style::animation::{interpolate, AnimatableValue};

/// State of an active CSS transition for a single property on a single node.
#[derive(Debug, Clone)]
pub struct TransitionState {
    /// The longhand being animated. Which properties interpolate, and how, is
    /// stated once on the property registry's rows.
    pub property: UiPropertyId,
    pub start_value: AnimatableValue,
    pub end_value: AnimatableValue,
    pub start_time_secs: f64,
    pub duration_secs: f32,
    pub timing_function: TimingFunction,
}

/// Active transitions for a canvas, keyed by DOM node index.
pub type ActiveTransitions = HashMap<u32, Vec<TransitionState>>;

// ---------------------------------------------------------------------------
// Cubic bezier easing
// ---------------------------------------------------------------------------

/// Evaluate a cubic bezier curve at parameter `u` for one axis.
fn bezier_component(p1: f32, p2: f32, u: f32) -> f32 {
    // B(u) = 3*(1-u)^2*u*p1 + 3*(1-u)*u^2*p2 + u^3
    let inv = 1.0 - u;
    3.0 * inv * inv * u * p1 + 3.0 * inv * u * u * p2 + u * u * u
}

/// Derivative of cubic bezier curve at parameter `u` for one axis.
fn bezier_derivative(p1: f32, p2: f32, u: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * p1 + 6.0 * inv * u * (p2 - p1) + 3.0 * u * u * (1.0 - p2)
}

/// Solve cubic bezier: given control points (x1,y1), (x2,y2) and an input `t`
/// (the x-axis value), find the corresponding y-axis value.
///
/// Uses Newton's method with binary search fallback.
fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }

    // Newton's method to find u such that bezier_x(u) = t
    let mut u = t; // initial guess
    for _ in 0..8 {
        let x = bezier_component(x1, x2, u) - t;
        let dx = bezier_derivative(x1, x2, u);
        if dx.abs() < 1e-6 {
            break;
        }
        u -= x / dx;
        u = u.clamp(0.0, 1.0);
    }

    // If Newton didn't converge well, fall back to binary search
    let residual = (bezier_component(x1, x2, u) - t).abs();
    if residual > 1e-4 {
        let mut lo = 0.0_f32;
        let mut hi = 1.0_f32;
        for _ in 0..20 {
            u = (lo + hi) * 0.5;
            let x = bezier_component(x1, x2, u);
            if x < t {
                lo = u;
            } else {
                hi = u;
            }
        }
        u = (lo + hi) * 0.5;
    }

    bezier_component(y1, y2, u)
}

/// Apply a CSS timing function to a linear progress value `t` in [0, 1].
pub fn apply_easing(timing: TimingFunction, t: f32) -> f32 {
    match timing {
        TimingFunction::Linear => t,
        TimingFunction::Ease => cubic_bezier(0.25, 0.1, 0.25, 1.0, t),
        TimingFunction::EaseIn => cubic_bezier(0.42, 0.0, 1.0, 1.0, t),
        TimingFunction::EaseOut => cubic_bezier(0.0, 0.0, 0.58, 1.0, t),
        TimingFunction::EaseInOut => cubic_bezier(0.42, 0.0, 0.58, 1.0, t),
    }
}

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

        // If there's already an active transition for this property, use its
        // current interpolated value as the new start so the animation
        // reverses smoothly.
        let start_value = if let Some(pos) = existing.iter().position(|ts| ts.property == row.id())
        {
            let prev = existing.remove(pos);
            let elapsed = (time_secs - prev.start_time_secs) as f32;
            let raw_t = (elapsed / prev.duration_secs).clamp(0.0, 1.0);
            let eased = apply_easing(prev.timing_function, raw_t);
            interpolate(&prev.start_value, &prev.end_value, eased)
        } else {
            old_value
        };

        existing.push(TransitionState {
            property: row.id(),
            start_value,
            end_value: new_value,
            start_time_secs: time_secs,
            duration_secs: declared.duration_secs,
            timing_function: declared.timing_function,
        });
    }
}

#[cfg(test)]
#[path = "tests/transition/mod.rs"]
mod tests;
