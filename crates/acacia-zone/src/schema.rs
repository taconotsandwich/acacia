use std::collections::HashSet;

use acacia_core::{AssetId, Color};
use glam::{Vec2, Vec3, Vec4};
use serde::{Deserialize, Serialize};

use crate::{ZoneBlend, ZoneError, ZoneErrorCode};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ZoneResolveMode {
    Ordered,
    Normalized,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ZoneValueKind {
    Bool,
    I32,
    U32,
    F32,
    Vec2,
    Vec3,
    Vec4,
    Color,
    Enum,
    AssetReference,
    NameReference,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ZoneFieldValue {
    Bool(bool),
    I32(i32),
    U32(u32),
    F32(f32),
    Vec2(Vec2),
    Vec3(Vec3),
    Vec4(Vec4),
    Color(Color),
    Enum(i32),
    AssetReference(AssetId),
    NameReference(String),
}

impl ZoneFieldValue {
    pub(crate) fn kind(&self) -> ZoneValueKind {
        match self {
            Self::Bool(_) => ZoneValueKind::Bool,
            Self::I32(_) => ZoneValueKind::I32,
            Self::U32(_) => ZoneValueKind::U32,
            Self::F32(_) => ZoneValueKind::F32,
            Self::Vec2(_) => ZoneValueKind::Vec2,
            Self::Vec3(_) => ZoneValueKind::Vec3,
            Self::Vec4(_) => ZoneValueKind::Vec4,
            Self::Color(_) => ZoneValueKind::Color,
            Self::Enum(_) => ZoneValueKind::Enum,
            Self::AssetReference(_) => ZoneValueKind::AssetReference,
            Self::NameReference(_) => ZoneValueKind::NameReference,
        }
    }

    fn components(&self) -> Vec<f64> {
        match self {
            Self::I32(v) | Self::Enum(v) => vec![f64::from(*v)],
            Self::U32(v) => vec![f64::from(*v)],
            Self::F32(v) => vec![f64::from(*v)],
            Self::Vec2(v) => v.to_array().map(f64::from).to_vec(),
            Self::Vec3(v) => v.to_array().map(f64::from).to_vec(),
            Self::Vec4(v) => v.to_array().map(f64::from).to_vec(),
            Self::Color(c) => vec![f64::from(c.r), f64::from(c.g), f64::from(c.b), f64::from(c.a)],
            _ => Vec::new(),
        }
    }

    #[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
    pub(crate) fn lerp(&self, source: &Self, factor: f32) -> Self {
        if factor == 0.0 {
            return self.clone();
        }
        if factor == 1.0 {
            return source.clone();
        }
        match (self, source) {
            (Self::F32(a), Self::F32(b)) => Self::F32(a * (1.0 - factor) + b * factor),
            (Self::Vec2(a), Self::Vec2(b)) => Self::Vec2(*a * (1.0 - factor) + *b * factor),
            (Self::Vec3(a), Self::Vec3(b)) => Self::Vec3(*a * (1.0 - factor) + *b * factor),
            (Self::Vec4(a), Self::Vec4(b)) => Self::Vec4(*a * (1.0 - factor) + *b * factor),
            (Self::Color(a), Self::Color(b)) => Self::Color(Color::from_linear(
                a.to_linear() * (1.0 - factor) + b.to_linear() * factor,
            )),
            _ => unreachable!("validated Lerp field kinds agree"),
        }
    }
}

macro_rules! field_conversion {
    ($($ty:ty => $variant:ident),* $(,)?) => {$(
        impl From<$ty> for ZoneFieldValue {
            fn from(value: $ty) -> Self { Self::$variant(value) }
        }
        impl TryFrom<ZoneFieldValue> for $ty {
            type Error = ZoneError;
            fn try_from(value: ZoneFieldValue) -> Result<Self, Self::Error> {
                match value {
                    ZoneFieldValue::$variant(value) => Ok(value),
                    _ => Err(ZoneError::new(ZoneErrorCode::InvalidValue, "field value kind differs from codec")),
                }
            }
        }
    )*};
}
field_conversion!(bool => Bool, i32 => I32, u32 => U32, f32 => F32, Vec2 => Vec2,
    Vec3 => Vec3, Vec4 => Vec4, Color => Color, AssetId => AssetReference, String => NameReference);

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ZoneRange {
    pub min: Option<f64>,
    pub max: Option<f64>,
}
impl ZoneRange {
    pub fn new(min: Option<f64>, max: Option<f64>) -> Result<Self, ZoneError> {
        let value = Self { min, max };
        value.validate()?;
        Ok(value)
    }
    fn validate(&self) -> Result<(), ZoneError> {
        if self.min.is_some_and(|v| !v.is_finite())
            || self.max.is_some_and(|v| !v.is_finite())
            || matches!((self.min, self.max), (Some(a), Some(b)) if a > b)
        {
            return Err(ZoneError::new(
                ZoneErrorCode::InvalidSchema,
                "invalid inclusive field range",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZoneEnumValue {
    pub name: String,
    pub value: i32,
}
impl ZoneEnumValue {
    pub fn new(name: impl Into<String>, value: i32) -> Self {
        Self {
            name: name.into(),
            value,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ZoneFieldSchema {
    pub name: String,
    pub value_kind: ZoneValueKind,
    pub default_value: ZoneFieldValue,
    pub blend: ZoneBlend,
    pub label: String,
    pub units: String,
    pub range: Option<ZoneRange>,
    pub enum_values: Vec<ZoneEnumValue>,
    pub asset_type: Option<String>,
    pub name_scope: Option<String>,
}

impl ZoneFieldSchema {
    #[expect(
        clippy::too_many_arguments,
        reason = "matches the approved schema constructor in both languages"
    )]
    pub fn new(
        name: String,
        value_kind: ZoneValueKind,
        default_value: ZoneFieldValue,
        blend: ZoneBlend,
        label: String,
        units: String,
        range: Option<ZoneRange>,
        enum_values: Vec<ZoneEnumValue>,
        asset_type: Option<String>,
        name_scope: Option<String>,
    ) -> Result<Self, ZoneError> {
        let field = Self {
            name,
            value_kind,
            default_value,
            blend,
            label,
            units,
            range,
            enum_values,
            asset_type,
            name_scope,
        };
        field.validate()?;
        Ok(field)
    }

    fn validate(&self) -> Result<(), ZoneError> {
        let invalid = |message| ZoneError::new(ZoneErrorCode::InvalidSchema, message);
        if self.name.is_empty()
            || !self
                .name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            return Err(invalid("field name must be nonempty canonical snake case"));
        }
        if self.blend == ZoneBlend::Lerp
            && !matches!(
                self.value_kind,
                ZoneValueKind::F32
                    | ZoneValueKind::Vec2
                    | ZoneValueKind::Vec3
                    | ZoneValueKind::Vec4
                    | ZoneValueKind::Color
            )
        {
            return Err(invalid("Lerp requires a floating value kind"));
        }
        if (self.value_kind == ZoneValueKind::NameReference) != self.name_scope.as_ref().is_some_and(|s| !s.is_empty())
            || (self.value_kind != ZoneValueKind::NameReference && self.name_scope.is_some())
        {
            return Err(invalid(
                "NameReference requires a name scope; other kinds cannot have one",
            ));
        }
        if (self.value_kind == ZoneValueKind::AssetReference) != self.asset_type.as_ref().is_some_and(|s| !s.is_empty())
            || (self.value_kind != ZoneValueKind::AssetReference && self.asset_type.is_some())
        {
            return Err(invalid("AssetReference requires its expected asset type"));
        }
        if let Some(range) = self.range {
            range.validate()?;
            if self.default_value.components().is_empty() {
                return Err(invalid("range requires a numeric kind"));
            }
        }
        let mut names = HashSet::new();
        let mut values = HashSet::new();
        for entry in &self.enum_values {
            if entry.name.is_empty() || !names.insert(&entry.name) || !values.insert(entry.value) {
                return Err(invalid("enum names and values must be unique and nonempty"));
            }
        }
        if (self.value_kind == ZoneValueKind::Enum) == self.enum_values.is_empty() {
            return Err(invalid("only Enum declares a nonempty enum domain"));
        }
        self.validate_value(&self.default_value).map_err(|mut error| {
            error.code = ZoneErrorCode::InvalidSchema;
            error
        })
    }

    pub(crate) fn validate_value(&self, value: &ZoneFieldValue) -> Result<(), ZoneError> {
        let invalid = |message| ZoneError::new(ZoneErrorCode::InvalidValue, message);
        if value.kind() != self.value_kind {
            return Err(invalid("field value kind differs from schema"));
        }
        for component in value.components() {
            if !component.is_finite() {
                return Err(invalid("field value must be finite"));
            }
            if self
                .range
                .is_some_and(|r| r.min.is_some_and(|m| component < m) || r.max.is_some_and(|m| component > m))
            {
                return Err(invalid("field value is outside its inclusive range"));
            }
        }
        if let ZoneFieldValue::Color(c) = value {
            for channel in [c.r, c.g, c.b, c.a] {
                if !channel.is_finite() || !(0.0..=1.0).contains(&channel) {
                    return Err(invalid("color channels must be finite values within 0..=1"));
                }
            }
        }
        if let ZoneFieldValue::Enum(value) = value
            && !self.enum_values.iter().any(|entry| entry.value == *value)
        {
            return Err(invalid("value is outside the declared enum domain"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ZoneSchema {
    pub type_name: String,
    pub resolve_mode: ZoneResolveMode,
    pub fields: Vec<ZoneFieldSchema>,
}

impl ZoneSchema {
    pub fn new(
        type_name: String,
        resolve_mode: ZoneResolveMode,
        fields: Vec<ZoneFieldSchema>,
    ) -> Result<Self, ZoneError> {
        let schema = Self {
            type_name,
            resolve_mode,
            fields,
        };
        schema.validate()?;
        Ok(schema)
    }
    pub fn validate(&self) -> Result<(), ZoneError> {
        if self.type_name.trim().is_empty() {
            return Err(ZoneError::new(
                ZoneErrorCode::InvalidSchema,
                "schema needs a stable type name",
            ));
        }
        let mut names = HashSet::new();
        for field in &self.fields {
            if !names.insert(&field.name) {
                return Err(ZoneError::new(ZoneErrorCode::InvalidSchema, "duplicate field name")
                    .context(&self.type_name, Some(&field.name)));
            }
            field
                .validate()
                .map_err(|e| e.context(&self.type_name, Some(&field.name)))?;
        }
        Ok(())
    }
}
