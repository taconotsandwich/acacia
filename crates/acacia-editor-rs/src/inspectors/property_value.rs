use acacia_core::engine::{ToGlam, ToScript};
use std::collections::BTreeMap;

use acacia_core::{AssetId, Color};
use acacia_value::Value;
use glam::{Quat, Vec2, Vec3, Vec4};
use serde::{Deserialize, Serialize};

/// Dynamically typed editor inspector property value backed by [`acacia_value::Value`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum PropertyValue {
    Null,
    UInt {
        #[serde(rename = "uintValue")]
        value: u64,
    },
    Value {
        value: Value,
        #[serde(rename = "typeName", default, skip_serializing_if = "Option::is_none")]
        type_name: Option<String>,
    },
    Node {
        #[serde(rename = "nodeValue")]
        value: String,
        #[serde(rename = "typeName", default, skip_serializing_if = "Option::is_none")]
        type_name: Option<String>,
    },
    Enum {
        #[serde(rename = "stringValue")]
        value: String,
        #[serde(rename = "typeName", default, skip_serializing_if = "Option::is_none")]
        type_name: Option<String>,
    },
    Reference {
        #[serde(rename = "referenceId", default)]
        reference_id: u64,
        #[serde(rename = "concreteTypeId")]
        concrete_type_id: Option<u64>,
        #[serde(rename = "typeName", default, skip_serializing_if = "Option::is_none")]
        type_name: Option<String>,
    },
    Array {
        items: Vec<PropertyValue>,
    },
    Table {
        fields: BTreeMap<String, PropertyValue>,
    },
}

impl PropertyValue {
    /// Wrap a canonical [`Value`] with no explicit type qualifier.
    pub fn value(value: Value) -> Self {
        Self::Value { value, type_name: None }
    }

    /// Wrap a canonical [`Value`] with an inspector type qualifier.
    pub fn typed_value(value: Value, type_name: impl Into<String>) -> Self {
        Self::Value {
            value,
            type_name: Some(type_name.into()),
        }
    }

    pub fn bool(value: bool) -> Self {
        Self::value(Value::Bool(value))
    }

    pub fn int(value: i64) -> Self {
        Self::value(Value::Int(value))
    }

    pub fn uint(value: u64) -> Self {
        Self::UInt { value }
    }

    pub fn float(value: f64) -> Self {
        Self::value(Value::Float(value))
    }

    pub fn string(value: impl Into<String>) -> Self {
        Self::value(Value::String(value.into()))
    }

    pub fn vec2(value: Vec2) -> Self {
        Self::value(Value::Vec2(value.to_script()))
    }

    pub fn vec3(value: Vec3) -> Self {
        Self::value(Value::Vec3(value.to_script()))
    }

    pub fn vec4(value: Vec4) -> Self {
        Self::value(Value::Vec4(value.to_script()))
    }

    pub fn quat(value: Quat) -> Self {
        Self::value(Value::Quat(value.to_script()))
    }

    pub fn color(value: Color) -> Self {
        Self::value(Value::Color(value))
    }

    pub fn asset(value: AssetId, type_name: Option<String>) -> Self {
        Self::Value {
            value: Value::Asset(value),
            type_name,
        }
    }

    pub fn id(value: u64) -> Self {
        Self::value(Value::Id(value))
    }

    pub fn node(value: impl Into<String>, type_name: Option<String>) -> Self {
        Self::Node {
            value: value.into(),
            type_name,
        }
    }

    pub fn enum_value(value: impl Into<String>, type_name: Option<String>) -> Self {
        Self::Enum {
            value: value.into(),
            type_name,
        }
    }

    pub fn reference(concrete_type_id: Option<u64>, type_name: Option<String>) -> Self {
        Self::Reference {
            reference_id: 0,
            concrete_type_id,
            type_name,
        }
    }

    pub fn array(items: Vec<PropertyValue>) -> Self {
        Self::Array { items }
    }

    pub fn table(fields: BTreeMap<String, PropertyValue>) -> Self {
        Self::Table { fields }
    }

    /// Inner canonical value when this property carries [`PropertyValue::Value`].
    pub fn as_value(&self) -> Option<&Value> {
        match self {
            Self::Value { value, .. } => Some(value),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        self.as_value().and_then(Value::as_bool)
    }

    pub fn as_int(&self) -> Option<i64> {
        self.as_value().and_then(Value::as_int)
    }

    pub fn as_uint(&self) -> Option<u64> {
        match self {
            Self::UInt { value } => Some(*value),
            _ => None,
        }
    }

    pub fn as_float(&self) -> Option<f64> {
        self.as_value().and_then(Value::as_f64)
    }

    pub fn as_vec2(&self) -> Option<Vec2> {
        self.as_value().and_then(Value::as_vec2).to_glam()
    }

    pub fn as_vec3(&self) -> Option<Vec3> {
        self.as_value().and_then(Value::as_vec3).to_glam()
    }

    pub fn as_vec4(&self) -> Option<Vec4> {
        self.as_value().and_then(Value::as_vec4).to_glam()
    }

    pub fn as_quat(&self) -> Option<Quat> {
        self.as_value().and_then(Value::as_quat).to_glam()
    }

    pub fn as_color(&self) -> Option<Color> {
        self.as_value().and_then(Value::as_color)
    }

    pub fn as_asset(&self) -> Option<AssetId> {
        self.as_value().and_then(Value::as_asset)
    }

    pub fn as_id(&self) -> Option<u64> {
        self.as_value().and_then(Value::as_id)
    }

    /// Text payload when this property holds a string value or an enum member name.
    pub fn as_string(&self) -> Option<&str> {
        match self {
            Self::Value {
                value: Value::String(value),
                ..
            } => Some(value.as_str()),
            Self::Enum { value, .. } => Some(value.as_str()),
            _ => None,
        }
    }

    pub fn type_name(&self) -> Option<&str> {
        match self {
            Self::Value { type_name, .. }
            | Self::Node { type_name, .. }
            | Self::Enum { type_name, .. }
            | Self::Reference { type_name, .. } => type_name.as_deref(),
            _ => None,
        }
    }

    pub fn as_items(&self) -> Option<&[PropertyValue]> {
        match self {
            Self::Array { items } => Some(items.as_slice()),
            _ => None,
        }
    }

    pub fn as_fields(&self) -> Option<&BTreeMap<String, PropertyValue>> {
        match self {
            Self::Table { fields } => Some(fields),
            _ => None,
        }
    }
}

impl From<Value> for PropertyValue {
    fn from(value: Value) -> Self {
        Self::value(value)
    }
}
