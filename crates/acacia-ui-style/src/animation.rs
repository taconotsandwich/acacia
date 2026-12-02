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

use acacia_core::Color;
use acacia_curve::Ease;
use acacia_ui_api::UiPropertyId;
use acacia_value::Value;
use glam::Vec4;

use crate::computed::ComputedStyle;
use crate::property::registry::{self, UiDamage};
use crate::property::{LengthPercentage, LengthPercentageAuto};

/// A computed-style value a transition can read and write.
///
/// A value that has no numeric form for the current frame (`auto`, a
/// percentage that is only resolved during layout) reports `None` and its
/// property does not start a transition.
pub trait Animatable: Copy {
    /// This value as something interpolation can move, when it has one.
    fn to_animatable(self) -> Option<Value>;
    /// This value replaced by an interpolated one of the matching kind.
    fn with_animatable(self, value: &Value) -> Self;
}

impl Animatable for f32 {
    fn to_animatable(self) -> Option<Value> {
        Some(Value::from_f32(self))
    }

    fn with_animatable(self, value: &Value) -> Self {
        match value {
            Value::Float(v) => *v as f32,
            _ => self,
        }
    }
}

impl Animatable for Color {
    fn to_animatable(self) -> Option<Value> {
        // UI style animations blend resolved CSS sRGB channels directly (linear-in-sRGB),
        // so carry them as `Value::Vec4` rather than linear-light `Value::Color`.
        Some(Value::Vec4(Vec4::new(self.r, self.g, self.b, self.a)))
    }

    fn with_animatable(self, value: &Value) -> Self {
        match value {
            Value::Vec4(v) => Self {
                r: v.x,
                g: v.y,
                b: v.z,
                a: v.w,
            },
            _ => self,
        }
    }
}

impl Animatable for LengthPercentage {
    fn to_animatable(self) -> Option<Value> {
        match self {
            Self::Px(px) => Some(Value::from_f32(px)),
            Self::Percent(_) | Self::Calc(_) => None,
        }
    }

    fn with_animatable(self, value: &Value) -> Self {
        match value {
            Value::Float(v) => Self::Px(*v as f32),
            _ => self,
        }
    }
}

impl Animatable for LengthPercentageAuto {
    fn to_animatable(self) -> Option<Value> {
        match self {
            Self::Px(px) => Some(Value::from_f32(px)),
            Self::Percent(_)
            | Self::Calc(_)
            | Self::Auto
            | Self::None
            | Self::MinContent
            | Self::MaxContent
            | Self::FitContent
            | Self::Content => None,
        }
    }

    fn with_animatable(self, value: &Value) -> Self {
        match value {
            Value::Float(v) => Self::Px(*v as f32),
            _ => self,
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
/// Which computed style property a [`Segment`] or [`timeline::Track`] drives.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AnimationTarget {
    /// A canonical UI style longhand.
    Longhand(UiPropertyId),
    /// A custom UI material property (`material-<name>`).
    MaterialProperty(String),
}

impl AnimationTarget {
    /// Canonical longhand identifier when this target drives a CSS longhand.
    pub const fn longhand(&self) -> Option<UiPropertyId> {
        match self {
            Self::Longhand(id) => Some(*id),
            Self::MaterialProperty(_) => None,
        }
    }

    /// Custom material property name when this target drives `material-<name>`.
    pub fn material_property(&self) -> Option<&str> {
        match self {
            Self::Longhand(_) => None,
            Self::MaterialProperty(name) => Some(name.as_str()),
        }
    }

    /// Property identifier carried on transition lifecycle events (`UiEventKey::transition`).
    pub fn event_property(&self) -> UiPropertyId {
        match self {
            Self::Longhand(id) => *id,
            Self::MaterialProperty(_) => *MATERIAL_PROPERTY_ID,
        }
    }
}

impl From<UiPropertyId> for AnimationTarget {
    fn from(id: UiPropertyId) -> Self {
        Self::Longhand(id)
    }
}

static MATERIAL_PROPERTY_ID: std::sync::LazyLock<UiPropertyId> =
    std::sync::LazyLock::new(|| registry::longhand_id("material").expect("a canonical longhand"));

#[derive(Debug, Clone, PartialEq)]
pub struct Segment {
    /// The longhand or material property being moved.
    pub target: AnimationTarget,
    pub start: Value,
    pub end: Value,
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
    pub fn value_at(&self, elapsed_secs: f32) -> Value {
        if elapsed_secs < 0.0 {
            return self.start.clone();
        }
        let eased = self.timing.evaluate(self.progress(elapsed_secs));
        acacia_value::interpolate(&self.start, &self.end, eased)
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
    let running = elapsed_secs < 0.0 || segment.progress(elapsed_secs) < 1.0;
    let value = segment.value_at(elapsed_secs);
    match &segment.target {
        AnimationTarget::MaterialProperty(property) => {
            style.material_properties.insert(property.clone(), value);
            Sample {
                damage: UiDamage::PAINT,
                composited: Composited::No,
                running,
            }
        }
        AnimationTarget::Longhand(property) => {
            let Some(row) = registry::descriptor(*property) else {
                return Sample {
                    damage: UiDamage::NONE,
                    composited: Composited::No,
                    running: false,
                };
            };
            row.set_animatable_value(style, &value);
            if row.damage().contains(UiDamage::COMPOSITE)
                && let Value::Float(multiplier) = value
            {
                return match running {
                    true => Sample {
                        damage: UiDamage::NONE,
                        composited: Composited::Multiply(multiplier as f32),
                        running,
                    },
                    false => Sample {
                        damage: row.damage(),
                        composited: Composited::Done,
                        running,
                    },
                };
            }
            Sample {
                damage: row.damage(),
                composited: Composited::No,
                running,
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/animation/mod.rs"]
mod tests;
