//! Interpolable style values.
//!
//! The property registry declares which longhands interpolate and how; this
//! module owns the values that interpolation moves between and the conversion
//! between a computed-style field and one of those values. Timing (easing,
//! duration, scheduling) belongs to the transition runtime, not here.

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
    fn from_animatable(self, value: &AnimatableValue) -> Self;
}

impl Animatable for f32 {
    fn to_animatable(self) -> Option<AnimatableValue> {
        Some(AnimatableValue::Float(self))
    }

    fn from_animatable(self, value: &AnimatableValue) -> Self {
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

    fn from_animatable(self, value: &AnimatableValue) -> Self {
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

    fn from_animatable(self, value: &AnimatableValue) -> Self {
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

    fn from_animatable(self, value: &AnimatableValue) -> Self {
        match value {
            AnimatableValue::Float(v) => Self::Px(*v),
            AnimatableValue::Color(_) => self,
        }
    }
}
