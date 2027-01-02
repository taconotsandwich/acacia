use alloc::string::String;

use serde::{Deserialize, Serialize};

use super::error::{SettingError, SettingErrorCode};
use crate::{AssetId, Color, Vector2, Vector3, Vector4};

/// The kind of value a setting field holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SettingValueKind {
    Bool,
    Int,
    UInt,
    Float,
    Vector2,
    Vector3,
    Vector4,
    Color,
    Enum,
    AssetReference,
    NameReference,
}

/// One value of a setting field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SettingValue {
    Bool(bool),
    Int(i32),
    UInt(u32),
    Float(f32),
    Vector2(Vector2),
    Vector3(Vector3),
    Vector4(Vector4),
    Color(Color),
    Enum(i32),
    AssetReference(AssetId),
    NameReference(String),
}

impl SettingValue {
    pub fn kind(&self) -> SettingValueKind {
        match self {
            Self::Bool(_) => SettingValueKind::Bool,
            Self::Int(_) => SettingValueKind::Int,
            Self::UInt(_) => SettingValueKind::UInt,
            Self::Float(_) => SettingValueKind::Float,
            Self::Vector2(_) => SettingValueKind::Vector2,
            Self::Vector3(_) => SettingValueKind::Vector3,
            Self::Vector4(_) => SettingValueKind::Vector4,
            Self::Color(_) => SettingValueKind::Color,
            Self::Enum(_) => SettingValueKind::Enum,
            Self::AssetReference(_) => SettingValueKind::AssetReference,
            Self::NameReference(_) => SettingValueKind::NameReference,
        }
    }

    pub(super) fn components_inline(&self) -> ([f64; 4], usize) {
        match self {
            Self::Int(v) | Self::Enum(v) => ([f64::from(*v), 0.0, 0.0, 0.0], 1),
            Self::UInt(v) => ([f64::from(*v), 0.0, 0.0, 0.0], 1),
            Self::Float(v) => ([f64::from(*v), 0.0, 0.0, 0.0], 1),
            Self::Vector2(v) => ([f64::from(v.x), f64::from(v.y), 0.0, 0.0], 2),
            Self::Vector3(v) => ([f64::from(v.x), f64::from(v.y), f64::from(v.z), 0.0], 3),
            Self::Vector4(v) => ([f64::from(v.x), f64::from(v.y), f64::from(v.z), f64::from(v.w)], 4),
            Self::Color(c) => (
                [f64::from(c.r()), f64::from(c.g()), f64::from(c.b()), f64::from(c.a())],
                4,
            ),
            _ => ([0.0; 4], 0),
        }
    }

    /// Moves this value toward `source` by `factor`. Both hold the same
    /// floating kind, which a `Lerp` field's validation guarantees; colors
    /// blend in linear light.
    pub fn lerp_in_place(&mut self, source: &Self, factor: f32) {
        if factor == 0.0 {
            return;
        }
        if factor == 1.0 {
            self.clone_from(source);
            return;
        }
        let inv = 1.0 - factor;
        match (self, source) {
            (Self::Float(a), Self::Float(b)) => *a = *a * inv + *b * factor,
            (Self::Vector2(a), Self::Vector2(b)) => *a = *a * inv + *b * factor,
            (Self::Vector3(a), Self::Vector3(b)) => *a = *a * inv + *b * factor,
            (Self::Vector4(a), Self::Vector4(b)) => *a = *a * inv + *b * factor,
            (Self::Color(a), Self::Color(b)) => {
                *a = Color::from_linear(a.to_linear() * inv + b.to_linear() * factor);
            }
            _ => unreachable!("validated Lerp field kinds agree"),
        }
    }
}

macro_rules! field_conversion {
    ($($ty:ty => $variant:ident),* $(,)?) => {$(
        impl From<$ty> for SettingValue {
            fn from(value: $ty) -> Self { Self::$variant(value) }
        }
        impl TryFrom<SettingValue> for $ty {
            type Error = SettingError;
            fn try_from(value: SettingValue) -> Result<Self, SettingError> {
                match value {
                    SettingValue::$variant(value) => Ok(value),
                    _ => Err(SettingError::new(SettingErrorCode::InvalidValue, "field value kind differs from codec")),
                }
            }
        }
    )*};
}
field_conversion!(bool => Bool, i32 => Int, u32 => UInt, f32 => Float, Vector2 => Vector2,
    Vector3 => Vector3, Vector4 => Vector4, Color => Color, AssetId => AssetReference, String => NameReference);

/// How a setting moves from the running value toward an override's value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum SettingBlend {
    /// Interpolate by the override's blend factor.
    Lerp,
    /// Take the override's value once its blend factor reaches 0.5.
    Step,
}

/// One setting of an override layer: whether the layer sets it, and the value
/// it sets. Only settings with `overrides` set take part in evaluation.
///
/// A profile document stores it as `{ overrides = .., value = .. }`.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingOverride<T> {
    pub overrides: bool,
    pub value: T,
}

impl<T> SettingOverride<T> {
    /// A setting the layer leaves alone; `value` is what an editor shows.
    pub const fn inherit(value: T) -> Self {
        Self {
            overrides: false,
            value,
        }
    }

    /// A setting the layer sets to `value`.
    pub const fn set(value: T) -> Self {
        Self { overrides: true, value }
    }
}
