use alloc::{string::String, vec::Vec};

use acacia_core::{AssetId, Color};
use glam::{Quat, Vec2, Vec3, Vec4};
use serde::{Deserialize, Serialize};

use crate::{Length, ValueShape, interpolate};

/// Dynamically typed engine and authoring value in the canonical fixed shape set.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    Vec2(Vec2),
    Vec3(Vec3),
    Vec4(Vec4),
    Quat(Quat),
    Color(Color),
    Length(Length),
    Asset(AssetId),
    Id(u64),
    String(String),
    List(Vec<Value>),
}

impl Value {
    /// Canonical shape of this value.
    pub const fn shape(&self) -> ValueShape {
        match self {
            Self::Bool(_) => ValueShape::Bool,
            Self::Int(_) => ValueShape::Int,
            Self::Float(_) => ValueShape::Float,
            Self::Vec2(_) => ValueShape::Vec2,
            Self::Vec3(_) => ValueShape::Vec3,
            Self::Vec4(_) => ValueShape::Vec4,
            Self::Quat(_) => ValueShape::Quat,
            Self::Color(_) => ValueShape::Color,
            Self::Length(_) => ValueShape::Length,
            Self::Asset(_) => ValueShape::Asset,
            Self::Id(_) => ValueShape::Id,
            Self::String(_) => ValueShape::String,
            Self::List(_) => ValueShape::List,
        }
    }

    /// Construct a default zero/empty value for `shape`.
    pub fn default_for(shape: ValueShape) -> Self {
        match shape {
            ValueShape::Bool => Self::Bool(false),
            ValueShape::Int => Self::Int(0),
            ValueShape::Float => Self::Float(0.0),
            ValueShape::Vec2 => Self::Vec2(Vec2::ZERO),
            ValueShape::Vec3 => Self::Vec3(Vec3::ZERO),
            ValueShape::Vec4 => Self::Vec4(Vec4::ZERO),
            ValueShape::Quat => Self::Quat(Quat::IDENTITY),
            ValueShape::Color => Self::Color(Color::default()),
            ValueShape::Length => Self::Length(Length::px(0.0)),
            ValueShape::Asset => Self::Asset(AssetId::default()),
            ValueShape::Id => Self::Id(0),
            ValueShape::String => Self::String(String::new()),
            ValueShape::List => Self::List(Vec::new()),
        }
    }

    /// Promote an `f32` losslessly into `Value::Float(f64)`.
    pub const fn from_f32(value: f32) -> Self {
        Self::Float(value as f64)
    }

    /// Promote an `i32` into `Value::Int(i64)`.
    pub const fn from_i32(value: i32) -> Self {
        Self::Int(value as i64)
    }

    /// Promote a `u32` into `Value::Int(i64)`.
    pub const fn from_u32(value: u32) -> Self {
        Self::Int(value as i64)
    }

    /// Interpolate between `self` and `other` at normalized progress `t`.
    pub fn interpolate(&self, other: &Self, t: f32) -> Self {
        interpolate(self, other, t)
    }

    /// Whether all numeric components in this value (and any nested list items) are finite.
    pub fn is_finite(&self) -> bool {
        match self {
            Self::Bool(_) | Self::Int(_) | Self::Asset(_) | Self::Id(_) | Self::String(_) => true,
            Self::Float(v) => v.is_finite(),
            Self::Vec2(v) => v.is_finite(),
            Self::Vec3(v) => v.is_finite(),
            Self::Vec4(v) => v.is_finite(),
            Self::Quat(q) => q.is_finite(),
            Self::Color(c) => [c.r, c.g, c.b, c.a].into_iter().all(f32::is_finite),
            Self::Length(l) => l.is_finite(),
            Self::List(items) => items.iter().all(Self::is_finite),
        }
    }

    /// Whether numeric components are finite and shape-specific invariants hold
    /// (unit-range `[0.0, 1.0]` for `Color`, non-zero length for `Quat`, and finite `f32` range for `Float`).
    pub fn is_valid(&self) -> bool {
        match self {
            Self::Color(c) => [c.r, c.g, c.b, c.a]
                .into_iter()
                .all(|channel| channel.is_finite() && (0.0..=1.0).contains(&channel)),
            Self::Quat(q) => q.is_finite() && q.length_squared() > 1e-12,
            Self::List(items) => items.iter().all(Self::is_valid),
            _ => self.is_finite(),
        }
    }

    pub const fn as_bool(&self) -> Option<bool> {
        match *self {
            Self::Bool(v) => Some(v),
            _ => None,
        }
    }

    pub const fn as_int(&self) -> Option<i64> {
        match *self {
            Self::Int(v) => Some(v),
            _ => None,
        }
    }

    pub fn as_i32(&self) -> Option<i32> {
        self.as_int().and_then(|v| i32::try_from(v).ok())
    }

    pub fn as_u32(&self) -> Option<u32> {
        self.as_int().and_then(|v| u32::try_from(v).ok())
    }

    pub const fn as_f64(&self) -> Option<f64> {
        match *self {
            Self::Float(v) => Some(v),
            _ => None,
        }
    }

    pub const fn as_f32(&self) -> Option<f32> {
        match *self {
            Self::Float(v) => Some(v as f32),
            _ => None,
        }
    }

    /// Extract a finite `f32` value, rejecting non-finite values and `f64` magnitudes that overflow `f32`.
    pub const fn as_finite_f32(&self) -> Option<f32> {
        match *self {
            Self::Float(v) if v.is_finite() => {
                let narrowed = v as f32;
                if narrowed.is_finite() { Some(narrowed) } else { None }
            }
            _ => None,
        }
    }

    pub const fn as_vec2(&self) -> Option<Vec2> {
        match *self {
            Self::Vec2(v) => Some(v),
            _ => None,
        }
    }

    pub const fn as_vec3(&self) -> Option<Vec3> {
        match *self {
            Self::Vec3(v) => Some(v),
            _ => None,
        }
    }

    pub const fn as_vec4(&self) -> Option<Vec4> {
        match *self {
            Self::Vec4(v) => Some(v),
            _ => None,
        }
    }

    pub const fn as_quat(&self) -> Option<Quat> {
        match *self {
            Self::Quat(v) => Some(v),
            _ => None,
        }
    }

    pub const fn as_color(&self) -> Option<Color> {
        match *self {
            Self::Color(v) => Some(v),
            _ => None,
        }
    }

    pub const fn as_length(&self) -> Option<Length> {
        match *self {
            Self::Length(v) => Some(v),
            _ => None,
        }
    }

    pub const fn as_asset(&self) -> Option<AssetId> {
        match *self {
            Self::Asset(v) => Some(v),
            _ => None,
        }
    }

    pub const fn as_id(&self) -> Option<u64> {
        match *self {
            Self::Id(v) => Some(v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(v) => Some(v.as_str()),
            _ => None,
        }
    }

    pub fn as_list(&self) -> Option<&[Value]> {
        match self {
            Self::List(v) => Some(v.as_slice()),
            _ => None,
        }
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<i32> for Value {
    fn from(value: i32) -> Self {
        Self::from_i32(value)
    }
}

impl From<u32> for Value {
    fn from(value: u32) -> Self {
        Self::from_u32(value)
    }
}

impl From<i64> for Value {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}

impl From<f32> for Value {
    fn from(value: f32) -> Self {
        Self::from_f32(value)
    }
}

impl From<f64> for Value {
    fn from(value: f64) -> Self {
        Self::Float(value)
    }
}

impl From<Vec2> for Value {
    fn from(value: Vec2) -> Self {
        Self::Vec2(value)
    }
}

impl From<Vec3> for Value {
    fn from(value: Vec3) -> Self {
        Self::Vec3(value)
    }
}

impl From<Vec4> for Value {
    fn from(value: Vec4) -> Self {
        Self::Vec4(value)
    }
}

impl From<Quat> for Value {
    fn from(value: Quat) -> Self {
        Self::Quat(value)
    }
}

impl From<Color> for Value {
    fn from(value: Color) -> Self {
        Self::Color(value)
    }
}

impl From<Length> for Value {
    fn from(value: Length) -> Self {
        Self::Length(value)
    }
}

impl From<AssetId> for Value {
    fn from(value: AssetId) -> Self {
        Self::Asset(value)
    }
}

impl From<String> for Value {
    fn from(value: String) -> Self {
        Self::String(value)
    }
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Self::String(String::from(value))
    }
}

impl From<Vec<Value>> for Value {
    fn from(value: Vec<Value>) -> Self {
        Self::List(value)
    }
}
