//! Authored particle values: constants, random ranges, curves, and parameter
//! bindings.
//!
//! Documented in full on [`ParticleValue`].

use std::fmt;
use std::marker::PhantomData;

use glam::{Vec2, Vec3, Vec4};
use serde::de::value::{MapAccessDeserializer, SeqAccessDeserializer};
use serde::de::{DeserializeOwned, IntoDeserializer, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::curve::{Curve, Gradient, Lerp};

mod sealed {
    pub trait Sealed {}
    impl Sealed for f32 {}
    impl Sealed for glam::Vec2 {}
    impl Sealed for glam::Vec3 {}
    impl Sealed for glam::Vec4 {}
}

/// A type a [`ParticleValue`] can produce: `f32`, `Vec2`, `Vec3` or `Vec4`.
///
/// Sealed: the evaluator, the GPU encoding and the parameter bindings are
/// written for exactly these.
pub trait ValueType:
    sealed::Sealed
    + Copy
    + Default
    + fmt::Debug
    + PartialEq
    + Lerp
    + Serialize
    + DeserializeOwned
    + Send
    + Sync
    + 'static
{
    /// Number of `f32` components.
    const COMPONENTS: usize;
    /// Human-readable name used in diagnostics.
    const NAME: &'static str;

    /// Pack into four floats (unused trailing components are zero).
    fn to_array(self) -> [f32; 4];
    /// Unpack from four floats (trailing components are ignored).
    fn from_array(values: [f32; 4]) -> Self;
}

impl ValueType for f32 {
    const COMPONENTS: usize = 1;
    const NAME: &'static str = "number";

    fn to_array(self) -> [f32; 4] {
        [self, 0.0, 0.0, 0.0]
    }

    fn from_array(values: [f32; 4]) -> Self {
        values[0]
    }
}

impl ValueType for Vec2 {
    const COMPONENTS: usize = 2;
    const NAME: &'static str = "2-vector";

    fn to_array(self) -> [f32; 4] {
        [self.x, self.y, 0.0, 0.0]
    }

    fn from_array(values: [f32; 4]) -> Self {
        Vec2::new(values[0], values[1])
    }
}

impl ValueType for Vec3 {
    const COMPONENTS: usize = 3;
    const NAME: &'static str = "3-vector";

    fn to_array(self) -> [f32; 4] {
        [self.x, self.y, self.z, 0.0]
    }

    fn from_array(values: [f32; 4]) -> Self {
        Vec3::new(values[0], values[1], values[2])
    }
}

impl ValueType for Vec4 {
    const COMPONENTS: usize = 4;
    const NAME: &'static str = "4-vector";

    fn to_array(self) -> [f32; 4] {
        Vec4::to_array(&self)
    }

    fn from_array(values: [f32; 4]) -> Self {
        Vec4::from_array(values)
    }
}

/// How a random range picks a point between its two ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum RandomMode {
    /// One random blend for every component: the result lies on the line
    /// between `min` and `max` (a uniform scale stays uniform).
    #[default]
    Uniform,
    /// An independent random blend per component: the result lies anywhere in
    /// the box spanned by `min` and `max`.
    PerComponent,
}

fn one() -> f32 {
    1.0
}

fn is_one(value: &f32) -> bool {
    *value == 1.0
}

fn is_uniform(mode: &RandomMode) -> bool {
    *mode == RandomMode::Uniform
}

/// A number or vector an effect authors: a constant, a random range, a
/// curve, a random blend between two curves, or a parameter binding.
///
/// Every number an effect authors that could reasonably vary (a lifetime, a
/// spawn rate, a gravity vector, a size over lifetime) is a [`ParticleValue`],
/// and every color is a [`ParticleColor`]. This is the shape Unity's
/// `MinMaxCurve`/`MinMaxGradient`, Godot's `*_min`/`*_max` + curve pairs and
/// Niagara's distributions converge on: a constant, a random range, a curve, a
/// random blend between two curves, or a value taken from a named
/// [parameter](crate::ParameterDecl) at run time.
///
/// ## What a curve is sampled against
///
/// A value is evaluated at an `x` in `[0, 1]` chosen by where it is used:
///
/// - spawn-time values (`initial.*`, emission rates, burst counts) use the
///   emitter's progress through its current cycle (`0` for an emitter with no
///   duration);
/// - modifier values use the particle's normalized age (`age / lifetime`).
///
/// Random draws are made once per particle and channel, so a particle keeps
/// the same point between two curves for its whole life.
///
/// ## On disk
///
/// A bare number (or a bare array for vectors and colors) is a constant, so a
/// constant reads exactly like a plain field. Every other mode is a table with
/// a `mode` key:
///
/// ```toml
/// speed = 5.0
/// lifetime = { mode = "Range", min = 1.0, max = 2.0 }
/// size = { mode = "Curve", curve = { keys = [{ t = 0.0, value = 1.0 }, { t = 1.0, value = 0.0 }] } }
/// drag = { mode = "Binding", parameter = "wind_drag" }
/// ```
///
/// `Expression` is reserved for a future expression graph: it parses, and the
/// validator rejects it, so content cannot start depending on an evaluator that
/// does not exist yet.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum ParticleValue<T: ValueType> {
    /// The same value everywhere.
    Constant(T),
    /// A random value between `min` and `max`, drawn once per particle (or
    /// once per decision for emitter-level values).
    Range {
        /// One end of the range.
        min: T,
        /// The other end of the range.
        max: T,
        /// How the point between the ends is drawn.
        random: RandomMode,
    },
    /// A curve sampled at `x`, scaled by `multiplier`.
    Curve {
        /// The curve.
        curve: Curve<T>,
        /// Scale applied to the sampled value.
        multiplier: f32,
    },
    /// A random blend between two curves sampled at `x`, scaled by
    /// `multiplier`.
    RangeCurve {
        /// One bounding curve.
        min: Curve<T>,
        /// The other bounding curve.
        max: Curve<T>,
        /// Scale applied to the blended value.
        multiplier: f32,
        /// How the blend between the curves is drawn.
        random: RandomMode,
    },
    /// The current value of a declared effect parameter, scaled by
    /// `multiplier`. Resolved per emitter instance each frame.
    Binding {
        /// The parameter name, as declared in the effect's `parameters`.
        parameter: String,
        /// Scale applied to the parameter value.
        multiplier: f32,
    },
    /// Reserved for a future expression graph; rejected by the validator.
    Expression {
        /// The expression source.
        source: String,
    },
}

impl<T: ValueType> Default for ParticleValue<T> {
    fn default() -> Self {
        Self::Constant(T::default())
    }
}

impl<T: ValueType> From<T> for ParticleValue<T> {
    fn from(value: T) -> Self {
        Self::Constant(value)
    }
}

impl<T: ValueType> ParticleValue<T> {
    /// A constant value.
    pub fn constant(value: T) -> Self {
        Self::Constant(value)
    }

    /// A uniform random range.
    pub fn range(min: T, max: T) -> Self {
        Self::Range {
            min,
            max,
            random: RandomMode::Uniform,
        }
    }

    /// A curve with a multiplier of `1`.
    pub fn curve(curve: Curve<T>) -> Self {
        Self::Curve {
            curve,
            multiplier: 1.0,
        }
    }

    /// A uniform random blend between two curves, with a multiplier of `1`.
    pub fn range_curve(min: Curve<T>, max: Curve<T>) -> Self {
        Self::RangeCurve {
            min,
            max,
            multiplier: 1.0,
            random: RandomMode::Uniform,
        }
    }

    /// A binding to the named parameter, with a multiplier of `1`.
    pub fn binding(parameter: impl Into<String>) -> Self {
        Self::Binding {
            parameter: parameter.into(),
            multiplier: 1.0,
        }
    }

    /// The value when it is a constant.
    pub fn as_constant(&self) -> Option<T> {
        match self {
            Self::Constant(value) => Some(*value),
            _ => None,
        }
    }

    /// The parameter this value binds to, if any.
    pub fn parameter(&self) -> Option<&str> {
        match self {
            Self::Binding { parameter, .. } => Some(parameter),
            _ => None,
        }
    }

    /// Every number this value is authored with (key values, range ends,
    /// multipliers), for finiteness checks.
    pub(crate) fn authored_numbers(&self) -> Vec<f32> {
        let mut out = Vec::new();
        let mut push = |value: T| out.extend_from_slice(&value.to_array()[..T::COMPONENTS]);
        match self {
            Self::Constant(value) => push(*value),
            Self::Range { min, max, .. } => {
                push(*min);
                push(*max);
            }
            Self::Curve { curve, .. } => curve.keys().iter().for_each(|key| push(key.value)),
            Self::RangeCurve { min, max, .. } => {
                min.keys().iter().for_each(|key| push(key.value));
                max.keys().iter().for_each(|key| push(key.value));
            }
            Self::Binding { .. } | Self::Expression { .. } => {}
        }
        match self {
            Self::Curve { multiplier, .. }
            | Self::RangeCurve { multiplier, .. }
            | Self::Binding { multiplier, .. } => out.push(*multiplier),
            _ => {}
        }
        out
    }
}

#[derive(Deserialize)]
#[serde(tag = "mode", deny_unknown_fields)]
#[serde(bound(deserialize = "T: ValueType"))]
enum TaggedValue<T: ValueType> {
    Constant {
        value: T,
    },
    Range {
        min: T,
        max: T,
        #[serde(default)]
        random: RandomMode,
    },
    Curve {
        curve: Curve<T>,
        #[serde(default = "one")]
        multiplier: f32,
    },
    RangeCurve {
        min: Curve<T>,
        max: Curve<T>,
        #[serde(default = "one")]
        multiplier: f32,
        #[serde(default)]
        random: RandomMode,
    },
    Binding {
        parameter: String,
        #[serde(default = "one")]
        multiplier: f32,
    },
    Expression {
        source: String,
    },
}

impl<T: ValueType> From<TaggedValue<T>> for ParticleValue<T> {
    fn from(tagged: TaggedValue<T>) -> Self {
        match tagged {
            TaggedValue::Constant { value } => Self::Constant(value),
            TaggedValue::Range { min, max, random } => Self::Range { min, max, random },
            TaggedValue::Curve { curve, multiplier } => Self::Curve { curve, multiplier },
            TaggedValue::RangeCurve {
                min,
                max,
                multiplier,
                random,
            } => Self::RangeCurve {
                min,
                max,
                multiplier,
                random,
            },
            TaggedValue::Binding {
                parameter,
                multiplier,
            } => Self::Binding {
                parameter,
                multiplier,
            },
            TaggedValue::Expression { source } => Self::Expression { source },
        }
    }
}

#[derive(Serialize)]
#[serde(tag = "mode")]
#[serde(bound(serialize = "T: ValueType"))]
enum TaggedValueRef<'a, T: ValueType> {
    Range {
        min: &'a T,
        max: &'a T,
        #[serde(skip_serializing_if = "is_uniform")]
        random: &'a RandomMode,
    },
    Curve {
        curve: &'a Curve<T>,
        #[serde(skip_serializing_if = "is_one")]
        multiplier: &'a f32,
    },
    RangeCurve {
        min: &'a Curve<T>,
        max: &'a Curve<T>,
        #[serde(skip_serializing_if = "is_one")]
        multiplier: &'a f32,
        #[serde(skip_serializing_if = "is_uniform")]
        random: &'a RandomMode,
    },
    Binding {
        parameter: &'a str,
        #[serde(skip_serializing_if = "is_one")]
        multiplier: &'a f32,
    },
    Expression {
        source: &'a str,
    },
}

impl<T: ValueType> Serialize for ParticleValue<T> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let tagged = match self {
            Self::Constant(value) => return value.serialize(serializer),
            Self::Range { min, max, random } => TaggedValueRef::Range { min, max, random },
            Self::Curve { curve, multiplier } => TaggedValueRef::Curve { curve, multiplier },
            Self::RangeCurve {
                min,
                max,
                multiplier,
                random,
            } => TaggedValueRef::RangeCurve {
                min,
                max,
                multiplier,
                random,
            },
            Self::Binding {
                parameter,
                multiplier,
            } => TaggedValueRef::Binding {
                parameter,
                multiplier,
            },
            Self::Expression { source } => TaggedValueRef::Expression { source },
        };
        tagged.serialize(serializer)
    }
}

/// The variance marker of [`BareOrTagged`]: it owns none of its types.
type Produces<Bare, Tagged, Out> = PhantomData<fn() -> (Bare, Tagged, Out)>;

/// Accepts a bare constant (number or array) or a `mode` table, handing the
/// table to `Tagged` and everything else to `Bare`.
struct BareOrTagged<Bare, Tagged, Out> {
    expecting: &'static str,
    marker: Produces<Bare, Tagged, Out>,
}

impl<Bare, Tagged, Out> BareOrTagged<Bare, Tagged, Out> {
    fn new(expecting: &'static str) -> Self {
        Self {
            expecting,
            marker: PhantomData,
        }
    }
}

impl<'de, Bare, Tagged, Out> Visitor<'de> for BareOrTagged<Bare, Tagged, Out>
where
    Bare: DeserializeOwned,
    Tagged: DeserializeOwned,
    Out: From<Bare> + From<Tagged>,
{
    type Value = Out;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.expecting)
    }

    fn visit_f64<E: serde::de::Error>(self, value: f64) -> Result<Out, E> {
        Bare::deserialize(value.into_deserializer()).map(Out::from)
    }

    fn visit_i64<E: serde::de::Error>(self, value: i64) -> Result<Out, E> {
        Bare::deserialize(value.into_deserializer()).map(Out::from)
    }

    fn visit_u64<E: serde::de::Error>(self, value: u64) -> Result<Out, E> {
        Bare::deserialize(value.into_deserializer()).map(Out::from)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Out, A::Error> {
        Bare::deserialize(SeqAccessDeserializer::new(seq)).map(Out::from)
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Out, A::Error> {
        Tagged::deserialize(MapAccessDeserializer::new(map)).map(Out::from)
    }
}

impl<'de, T: ValueType> Deserialize<'de> for ParticleValue<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(BareOrTagged::<T, TaggedValue<T>, Self>::new(
            "a constant (a number or an array) or a table with a `mode` key",
        ))
    }
}

include!("value/color.rs");

#[cfg(test)]
#[path = "tests/value/mod.rs"]
mod tests;
