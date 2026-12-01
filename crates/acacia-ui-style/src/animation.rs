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

use acacia_curve::Ease;
use acacia_ui_api::UiPropertyId;

use crate::computed::ComputedStyle;
use crate::property::registry::{self, UiDamage};
use crate::property::{Color, LengthPercentage, LengthPercentageAuto};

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
        (AnimatableValue::Float(a), AnimatableValue::Float(b)) => AnimatableValue::Float(a + (b - a) * t),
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
    pub timing: Ease,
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
        let eased = self.timing.evaluate(self.progress(elapsed_secs));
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
    if row.damage().contains(UiDamage::COMPOSITE)
        && let AnimatableValue::Float(multiplier) = value
    {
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
