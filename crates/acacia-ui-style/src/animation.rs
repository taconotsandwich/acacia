//! The one place a computed style is animated.
//!
//! The property registry declares which longhands interpolate, how, and what
//! their movement costs; this module owns the values that interpolation moves
//! between, the pacing that decides where between them a moment falls, and the
//! single write that puts the result back on a computed style. A transition is
//! one [`Segment`]; a keyframe track is a run of them. Both reach a computed
//! value only through [`sample`], so there is one interpolator and one damage
//! path for every animated property.

pub mod timeline;

use acacia_ui_api::UiPropertyId;

use crate::computed::ComputedStyle;
use crate::property::registry::{self, UiDamage};
use crate::property::{
    Color, LengthPercentage, LengthPercentageAuto, StepPosition, Steps, TimingFunction,
};

/// One value an interpolating property moves between.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum AnimatableValue {
    Float(f32),
    Color(Color),
}

/// Linearly interpolate between two animatable values at progress `t`.
///
/// Mismatched kinds cannot be blended, so the end value applies at once.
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
        _ => *end,
    }
}

/// A computed-style value a transition can read and write.
///
/// A value that has no numeric form for the current frame (`auto`, a
/// percentage that is only resolved during layout) reports `None` and its
/// property does not start a transition.
pub trait Animatable: Copy {
    /// This value as something interpolation can move, when it has one.
    fn to_animatable(self) -> Option<AnimatableValue>;
    /// This value replaced by an interpolated one of the matching kind.
    fn with_animatable(self, value: &AnimatableValue) -> Self;
}

impl Animatable for f32 {
    fn to_animatable(self) -> Option<AnimatableValue> {
        Some(AnimatableValue::Float(self))
    }

    fn with_animatable(self, value: &AnimatableValue) -> Self {
        match value {
            AnimatableValue::Float(v) => *v,
            AnimatableValue::Color(_) => self,
        }
    }
}

impl Animatable for Color {
    fn to_animatable(self) -> Option<AnimatableValue> {
        Some(AnimatableValue::Color(self))
    }

    fn with_animatable(self, value: &AnimatableValue) -> Self {
        match value {
            AnimatableValue::Color(v) => *v,
            AnimatableValue::Float(_) => self,
        }
    }
}

impl Animatable for LengthPercentage {
    fn to_animatable(self) -> Option<AnimatableValue> {
        match self {
            Self::Px(px) => Some(AnimatableValue::Float(px)),
            Self::Percent(_) => None,
        }
    }

    fn with_animatable(self, value: &AnimatableValue) -> Self {
        match value {
            AnimatableValue::Float(v) => Self::Px(*v),
            AnimatableValue::Color(_) => self,
        }
    }
}

impl Animatable for LengthPercentageAuto {
    fn to_animatable(self) -> Option<AnimatableValue> {
        match self {
            Self::Px(px) => Some(AnimatableValue::Float(px)),
            Self::Percent(_) | Self::Auto => None,
        }
    }

    fn with_animatable(self, value: &AnimatableValue) -> Self {
        match value {
            AnimatableValue::Float(v) => Self::Px(*v),
            AnimatableValue::Color(_) => self,
        }
    }
}

// ---------------------------------------------------------------------------
// Pacing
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

/// Where a staircase stands at a linear progress value `t` in [0, 1].
///
/// The count is how many equal jumps the movement is made of; the position is
/// which of the interval's ends they happen at, which is what decides whether
/// the first jump is already behind the movement when it starts and whether
/// the last one lands on the end value.
fn stepped(steps: Steps, t: f32) -> f32 {
    let count = steps.count as f32;
    let climbed = (t * count).floor();
    let value = match steps.position {
        StepPosition::JumpStart => (climbed + 1.0) / count,
        StepPosition::JumpEnd => climbed / count,
        StepPosition::JumpNone => climbed / (count - 1.0),
        StepPosition::JumpBoth => (climbed + 1.0) / (count + 1.0),
    };
    value.clamp(0.0, 1.0)
}

/// Apply a CSS timing function to a linear progress value `t` in [0, 1].
pub fn ease(timing: TimingFunction, t: f32) -> f32 {
    match timing {
        TimingFunction::Linear => t,
        TimingFunction::Ease => cubic_bezier(0.25, 0.1, 0.25, 1.0, t),
        TimingFunction::EaseIn => cubic_bezier(0.42, 0.0, 1.0, 1.0, t),
        TimingFunction::EaseOut => cubic_bezier(0.0, 0.0, 0.58, 1.0, t),
        TimingFunction::EaseInOut => cubic_bezier(0.42, 0.0, 0.58, 1.0, t),
        TimingFunction::CubicBezier(curve) => {
            cubic_bezier(curve.x1, curve.y1, curve.x2, curve.y2, t)
        }
        TimingFunction::Steps(staircase) => stepped(staircase, t),
    }
}

// ---------------------------------------------------------------------------
// Sampling
// ---------------------------------------------------------------------------

/// One stretch of movement for one longhand: what it moves between, over how
/// long, and how the movement is paced.
///
/// A transition holds a single segment; a compiled keyframe track holds a run
/// of them. Neither interprets it: [`sample`] is what turns elapsed time into
/// a written computed value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    /// The longhand being moved. Which properties interpolate, and how, is
    /// stated once on the property registry's rows.
    pub property: UiPropertyId,
    pub start: AnimatableValue,
    pub end: AnimatableValue,
    pub duration_secs: f32,
    pub timing: TimingFunction,
}

impl Segment {
    /// How far through the segment `elapsed_secs` falls, before easing.
    ///
    /// A segment with no duration is over the instant it starts.
    pub fn progress(&self, elapsed_secs: f32) -> f32 {
        if self.duration_secs > 0.0 {
            (elapsed_secs / self.duration_secs).clamp(0.0, 1.0)
        } else {
            1.0
        }
    }

    /// The value the segment holds `elapsed_secs` after it started.
    ///
    /// A negative elapsed time is a movement that has not begun: it is waiting
    /// out a delay, and what is on screen until it does is the value it starts
    /// from, whatever its pacing would make of a progress of zero.
    pub fn value_at(&self, elapsed_secs: f32) -> AnimatableValue {
        if elapsed_secs < 0.0 {
            return self.start;
        }
        let eased = ease(self.timing, self.progress(elapsed_secs));
        interpolate(&self.start, &self.end, eased)
    }
}

/// What the compositor does with a sampled value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Composited {
    /// The property is not promoted; the compositor has no say in it.
    No,
    /// The compositor multiplies this value into the layer the node already
    /// has, in place of a repaint.
    Multiply(f32),
    /// The promoted property stopped here: the compositor gives the value
    /// back and the node paints it once.
    Done,
}

/// What one written value cost the node it was written to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    /// What the node must redo for the value to show. Empty for as long as
    /// the compositor is carrying the value instead.
    pub damage: UiDamage,
    /// What the compositor does with the value.
    pub composited: Composited,
    /// Whether the segment has more values to give after this one.
    pub running: bool,
}

/// Write one segment's value for `elapsed_secs` onto `style`, and report what
/// the write cost.
///
/// This is the only path from elapsed time to an animated computed value: a
/// property's interpolation kind, its damage, and whether the compositor can
/// carry it are all read from its registry row here, once.
pub fn sample(style: &mut ComputedStyle, segment: &Segment, elapsed_secs: f32) -> Sample {
    let Some(row) = registry::descriptor(segment.property) else {
        return Sample {
            damage: UiDamage::NONE,
            composited: Composited::No,
            running: false,
        };
    };

    let value = segment.value_at(elapsed_secs);
    row.set_animatable_value(style, &value);
    // A movement that has not begun still has values to give: it is waiting
    // out its delay, and landing on the end value when the wait is over is the
    // whole point of a delayed change.
    let running = elapsed_secs < 0.0 || segment.progress(elapsed_secs) < 1.0;

    // A promoted property costs nothing while it moves: the compositor scales
    // the layer the node already painted. It costs a repaint once, at the end,
    // to bake the value the compositor was carrying back into that paint.
    if row.damage().contains(UiDamage::COMPOSITE) {
        if let AnimatableValue::Float(multiplier) = value {
            return match running {
                true => Sample {
                    damage: UiDamage::NONE,
                    composited: Composited::Multiply(multiplier),
                    running,
                },
                false => Sample {
                    damage: row.damage(),
                    composited: Composited::Done,
                    running,
                },
            };
        }
    }

    // Anything else costs exactly what its own row declares; a layout rebuild
    // repaints on its own.
    Sample {
        damage: row.damage(),
        composited: Composited::No,
        running,
    }
}

#[cfg(test)]
#[path = "tests/animation/mod.rs"]
mod tests;
