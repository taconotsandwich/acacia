use std::collections::HashMap;

use acacia_ui_style::property::{Color, LengthPercentage, LengthPercentageAuto, TimingFunction};
use acacia_ui_style::ComputedStyle;

/// Value types that can be interpolated during CSS transitions.
#[derive(Debug, Clone, PartialEq)]
pub enum AnimatableValue {
    Float(f32),
    Color(Color),
}

/// State of an active CSS transition for a single property on a single node.
#[derive(Debug, Clone)]
pub struct TransitionState {
    pub property: String,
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

// ---------------------------------------------------------------------------
// Interpolation
// ---------------------------------------------------------------------------

/// Linearly interpolate between two animatable values at progress `t`.
pub fn interpolate(start: &AnimatableValue, end: &AnimatableValue, t: f32) -> AnimatableValue {
    match (start, end) {
        (AnimatableValue::Float(a), AnimatableValue::Float(b)) => {
            AnimatableValue::Float(a + (b - a) * t)
        }
        (AnimatableValue::Color(a), AnimatableValue::Color(b)) => AnimatableValue::Color(Color {
            r: a.r + (b.r - a.r) * t,
            g: a.g + (b.g - a.g) * t,
            b: a.b + (b.b - a.b) * t,
            a: a.a + (b.a - a.a) * t,
        }),
        _ => end.clone(),
    }
}

// ---------------------------------------------------------------------------
// Extract / apply animatable values from/to ComputedStyle
// ---------------------------------------------------------------------------

fn lpa_to_float(v: &LengthPercentageAuto) -> Option<f32> {
    match v {
        LengthPercentageAuto::Px(px) => Some(*px),
        _ => None,
    }
}

fn lp_to_float(v: &LengthPercentage) -> Option<f32> {
    match v {
        LengthPercentage::Px(px) => Some(*px),
        _ => None,
    }
}

/// Extract the current value of a named animatable CSS property from a computed style.
pub fn extract_animatable(style: &ComputedStyle, property: &str) -> Option<AnimatableValue> {
    match property {
        "opacity" => Some(AnimatableValue::Float(style.opacity)),
        "color" => Some(AnimatableValue::Color(style.color)),
        "background-color" => Some(AnimatableValue::Color(style.background_color)),
        "border-color" => Some(AnimatableValue::Color(style.border_color.top)),
        "font-size" => Some(AnimatableValue::Float(style.font_size)),
        "width" => lpa_to_float(&style.width).map(AnimatableValue::Float),
        "height" => lpa_to_float(&style.height).map(AnimatableValue::Float),
        "border-radius" => lp_to_float(&style.border_radius.top_left).map(AnimatableValue::Float),
        _ => None,
    }
}

/// Apply an interpolated animatable value back to a computed style for the given property.
pub fn apply_animatable(style: &mut ComputedStyle, property: &str, value: &AnimatableValue) {
    match (property, value) {
        ("opacity", AnimatableValue::Float(v)) => style.opacity = *v,
        ("color", AnimatableValue::Color(c)) => style.color = *c,
        ("background-color", AnimatableValue::Color(c)) => style.background_color = *c,
        ("border-color", AnimatableValue::Color(c)) => {
            style.border_color.top = *c;
            style.border_color.right = *c;
            style.border_color.bottom = *c;
            style.border_color.left = *c;
        }
        ("font-size", AnimatableValue::Float(v)) => style.font_size = *v,
        ("width", AnimatableValue::Float(v)) => style.width = LengthPercentageAuto::Px(*v),
        ("height", AnimatableValue::Float(v)) => style.height = LengthPercentageAuto::Px(*v),
        ("border-radius", AnimatableValue::Float(v)) => {
            let lp = LengthPercentage::Px(*v);
            style.border_radius.top_left = lp;
            style.border_radius.top_right = lp;
            style.border_radius.bottom_right = lp;
            style.border_radius.bottom_left = lp;
        }
        _ => {}
    }
}

/// Returns `true` if the property affects layout (as opposed to paint-only).
pub fn is_layout_affecting(property: &str) -> bool {
    matches!(property, "width" | "height" | "font-size" | "border-radius")
}

/// Returns `true` if transitioning this property qualifies for compositor layer
/// promotion. Promoted properties can be animated without re-emitting geometry;
/// only the cached instances' alpha channel needs adjustment.
pub fn is_compositor_promoted(property: &str) -> bool {
    property == "opacity"
}

/// Animatable property names that we support.
const ANIMATABLE_PROPERTIES: &[&str] = &[
    "opacity",
    "color",
    "background-color",
    "border-color",
    "font-size",
    "width",
    "height",
    "border-radius",
];

/// Given old and new styles, detect which animatable properties changed and
/// start transitions for any that have a matching `transition` entry in the
/// new style.
pub fn detect_transitions(
    old_style: &ComputedStyle,
    new_style: &ComputedStyle,
    existing: &mut Vec<TransitionState>,
    time_secs: f64,
) {
    for &prop_name in ANIMATABLE_PROPERTIES {
        let old_val = match extract_animatable(old_style, prop_name) {
            Some(v) => v,
            None => continue,
        };
        let new_val = match extract_animatable(new_style, prop_name) {
            Some(v) => v,
            None => continue,
        };
        if old_val == new_val {
            continue;
        }

        // Check if the new style declares a transition for this property.
        let transition_entry = new_style
            .transition
            .iter()
            .find(|t| t.property == prop_name || t.property == "all");
        let transition_entry = match transition_entry {
            Some(t) => t,
            None => continue,
        };
        if transition_entry.duration_secs <= 0.0 {
            continue;
        }

        // If there's already an active transition for this property, use its
        // current interpolated value as the new start so the animation
        // reverses smoothly.
        let start_value = if let Some(pos) = existing.iter().position(|ts| ts.property == prop_name)
        {
            let prev = existing.remove(pos);
            let elapsed = (time_secs - prev.start_time_secs) as f32;
            let raw_t = (elapsed / prev.duration_secs).clamp(0.0, 1.0);
            let eased = apply_easing(prev.timing_function, raw_t);
            interpolate(&prev.start_value, &prev.end_value, eased)
        } else {
            old_val
        };

        existing.push(TransitionState {
            property: prop_name.to_string(),
            start_value,
            end_value: new_val,
            start_time_secs: time_secs,
            duration_secs: transition_entry.duration_secs,
            timing_function: transition_entry.timing_function,
        });
    }
}

#[cfg(test)]
#[path = "tests/transition/mod.rs"]
mod tests;
