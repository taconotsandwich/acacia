//! Per-camera render feature enablement and setting overrides.
//!
//! [`CameraRenderOverrides`] attaches to any 3D or 2D camera entity and layers
//! feature enable/disable switches and per-feature setting overrides above the
//! camera's assigned renderer and below any spatial [`acacia_zone`] overrides:
//! `renderer < CameraRenderOverrides < Zone`.

use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_api_desc as desc;
use acacia_binary::{Table, Value};
use acacia_core::{AssetId, Color, SettingValue, SettingValueKind, Vector2, Vector3, Vector4};
use acacia_ecs::{Component, Resource, World};
use acacia_node::{DescriptorField, DescriptorFieldGroup, NodeComponentRegistry, NodeError};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::camera::CurrentRenderCamera;
use crate::camera_source::CameraSourceKind;
use crate::feature::NativeRenderFeature;

/// Error validating a [`CameraRenderOverrides`] mutation or authored entry.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CameraRenderOverridesWriteError {
    #[error("feature ID must not be empty")]
    EmptyFeatureId,
    #[error("setting key must not be empty")]
    EmptySettingKey,
    #[error("{0}")]
    InvalidSettingValue(&'static str),
}

/// Validate a render feature identifier for [`CameraRenderOverrides`].
pub fn check_feature_id(feature_id: &str) -> Result<&str, CameraRenderOverridesWriteError> {
    if feature_id.trim().is_empty() {
        return Err(CameraRenderOverridesWriteError::EmptyFeatureId);
    }
    Ok(feature_id)
}

/// Validate a render feature setting key for [`CameraRenderOverrides`].
pub fn check_setting_key(key: &str) -> Result<&str, CameraRenderOverridesWriteError> {
    if key.trim().is_empty() {
        return Err(CameraRenderOverridesWriteError::EmptySettingKey);
    }
    Ok(key)
}

/// Validate a [`SettingValue`] before writing it into [`CameraRenderOverrides`].
pub fn check_setting_value(value: &SettingValue) -> Result<(), CameraRenderOverridesWriteError> {
    match value {
        SettingValue::Float(v) if !v.is_finite() => Err(CameraRenderOverridesWriteError::InvalidSettingValue(
            "F32 setting value must be finite",
        )),
        SettingValue::Vector2(v) if !v.is_finite() => Err(CameraRenderOverridesWriteError::InvalidSettingValue(
            "Vec2 setting value must be finite",
        )),
        SettingValue::Vector3(v) if !v.is_finite() => Err(CameraRenderOverridesWriteError::InvalidSettingValue(
            "Vec3 setting value must be finite",
        )),
        SettingValue::Vector4(v) if !v.is_finite() => Err(CameraRenderOverridesWriteError::InvalidSettingValue(
            "Vec4 setting value must be finite",
        )),
        SettingValue::Color(c)
            if [c.r(), c.g(), c.b(), c.a()]
                .into_iter()
                .any(|channel| !channel.is_finite() || !(0.0..=1.0).contains(&channel)) =>
        {
            Err(CameraRenderOverridesWriteError::InvalidSettingValue(
                "Color setting value must have finite RGBA channels within 0..=1",
            ))
        }
        _ => Ok(()),
    }
}

/// Convert a [`SettingValue`] into its canonical binary-value representation.
pub fn setting_value_to_binary_value(value: &SettingValue) -> Result<Value, CameraRenderOverridesWriteError> {
    check_setting_value(value)?;
    Ok(match value {
        SettingValue::Bool(v) => Value::Boolean(*v),
        SettingValue::Int(v) | SettingValue::Enum(v) => Value::Integer(i64::from(*v)),
        SettingValue::UInt(v) => Value::Integer(i64::from(*v)),
        SettingValue::Float(v) => Value::Float(f64::from(*v)),
        SettingValue::Vector2(v) => Value::Array(vec![Value::Float(f64::from(v.x)), Value::Float(f64::from(v.y))]),
        SettingValue::Vector3(v) => Value::Array(vec![
            Value::Float(f64::from(v.x)),
            Value::Float(f64::from(v.y)),
            Value::Float(f64::from(v.z)),
        ]),
        SettingValue::Vector4(v) => Value::Array(vec![
            Value::Float(f64::from(v.x)),
            Value::Float(f64::from(v.y)),
            Value::Float(f64::from(v.z)),
            Value::Float(f64::from(v.w)),
        ]),
        SettingValue::Color(c) => {
            let mut table = Table::new();
            table.insert("r".to_owned(), Value::Float(f64::from(c.r())));
            table.insert("g".to_owned(), Value::Float(f64::from(c.g())));
            table.insert("b".to_owned(), Value::Float(f64::from(c.b())));
            table.insert("a".to_owned(), Value::Float(f64::from(c.a())));
            Value::Table(table)
        }
        SettingValue::AssetReference(id) => Value::String(id.to_string()),
        SettingValue::NameReference(name) => Value::String(name.clone()),
    })
}

/// Decode a [`SettingValue`] of the specified `kind` from its binary-value wire form.
pub fn setting_value_from_binary_value(
    kind: SettingValueKind,
    value: &Value,
) -> Result<SettingValue, CameraRenderOverridesWriteError> {
    let invalid = |msg| CameraRenderOverridesWriteError::InvalidSettingValue(msg);
    let read_f32 = |v: &Value| -> Result<f32, CameraRenderOverridesWriteError> {
        let number = v
            .as_float()
            .map(|f| f as f32)
            .or_else(|| v.as_integer().map(|i| i as f32))
            .ok_or_else(|| invalid("expected a numeric setting value"))?;
        if !number.is_finite() {
            return Err(invalid("numeric setting value must be finite"));
        }
        Ok(number)
    };
    let read_vec = |v: &Value, len: usize| -> Result<Vec<f32>, CameraRenderOverridesWriteError> {
        let items = v
            .as_array()
            .filter(|items| items.len() == len)
            .ok_or_else(|| invalid("vector setting value has unexpected length"))?;
        items.iter().map(read_f32).collect()
    };

    let decoded = match kind {
        SettingValueKind::Bool => SettingValue::Bool(
            value
                .as_bool()
                .ok_or_else(|| invalid("expected a Bool setting value"))?,
        ),
        SettingValueKind::Int => {
            let int = value
                .as_integer()
                .and_then(|v| i32::try_from(v).ok())
                .ok_or_else(|| invalid("expected an I32 setting value"))?;
            SettingValue::Int(int)
        }
        SettingValueKind::UInt => {
            let uint = value
                .as_integer()
                .and_then(|v| u32::try_from(v).ok())
                .ok_or_else(|| invalid("expected a U32 setting value"))?;
            SettingValue::UInt(uint)
        }
        SettingValueKind::Float => SettingValue::Float(read_f32(value)?),
        SettingValueKind::Vector2 => {
            let coords = read_vec(value, 2)?;
            SettingValue::Vector2(Vector2::new(coords[0], coords[1]))
        }
        SettingValueKind::Vector3 => {
            let coords = read_vec(value, 3)?;
            SettingValue::Vector3(Vector3::new(coords[0], coords[1], coords[2]))
        }
        SettingValueKind::Vector4 => {
            let coords = read_vec(value, 4)?;
            SettingValue::Vector4(Vector4::new(coords[0], coords[1], coords[2], coords[3]))
        }
        SettingValueKind::Color => {
            let table = value
                .as_table()
                .ok_or_else(|| invalid("expected a Color table with r, g, b, a fields"))?;
            let read_channel = |name: &str| {
                table
                    .get(name)
                    .ok_or_else(|| invalid("Color setting value must provide r, g, b, and a"))
                    .and_then(read_f32)
            };
            Color::try_new(
                read_channel("r")?,
                read_channel("g")?,
                read_channel("b")?,
                read_channel("a")?,
            )
            .map(SettingValue::Color)
            .ok_or_else(|| invalid("Color channels must lie in 0..=1"))?
        }
        SettingValueKind::Enum => {
            let member = value
                .as_integer()
                .and_then(|v| i32::try_from(v).ok())
                .ok_or_else(|| invalid("expected an Enum integer setting value"))?;
            SettingValue::Enum(member)
        }
        SettingValueKind::AssetReference => {
            let raw = value
                .as_str()
                .ok_or_else(|| invalid("expected an AssetReference string setting value"))?;
            let id = if raw.is_empty() {
                AssetId::NIL
            } else {
                raw.parse::<AssetId>()
                    .map_err(|_| invalid("AssetReference setting value is not a valid UUID"))?
            };
            SettingValue::AssetReference(id)
        }
        SettingValueKind::NameReference => SettingValue::NameReference(
            value
                .as_str()
                .ok_or_else(|| invalid("expected a NameReference string setting value"))?
                .to_owned(),
        ),
    };
    check_setting_value(&decoded)?;
    Ok(decoded)
}

/// Stable tag byte for [`SettingValueKind`] across FFI.
pub const fn setting_value_kind_to_u8(kind: SettingValueKind) -> u8 {
    match kind {
        SettingValueKind::Bool => 0,
        SettingValueKind::Int => 1,
        SettingValueKind::UInt => 2,
        SettingValueKind::Float => 3,
        SettingValueKind::Vector2 => 4,
        SettingValueKind::Vector3 => 5,
        SettingValueKind::Vector4 => 6,
        SettingValueKind::Color => 7,
        SettingValueKind::Enum => 8,
        SettingValueKind::AssetReference => 9,
        SettingValueKind::NameReference => 10,
    }
}

/// Decode a stable tag byte into [`SettingValueKind`].
pub const fn setting_value_kind_from_u8(tag: u8) -> Option<SettingValueKind> {
    match tag {
        0 => Some(SettingValueKind::Bool),
        1 => Some(SettingValueKind::Int),
        2 => Some(SettingValueKind::UInt),
        3 => Some(SettingValueKind::Float),
        4 => Some(SettingValueKind::Vector2),
        5 => Some(SettingValueKind::Vector3),
        6 => Some(SettingValueKind::Vector4),
        7 => Some(SettingValueKind::Color),
        8 => Some(SettingValueKind::Enum),
        9 => Some(SettingValueKind::AssetReference),
        10 => Some(SettingValueKind::NameReference),
        _ => None,
    }
}

fn kind_name(kind: SettingValueKind) -> &'static str {
    match kind {
        SettingValueKind::Bool => "Bool",
        SettingValueKind::Int => "I32",
        SettingValueKind::UInt => "U32",
        SettingValueKind::Float => "F32",
        SettingValueKind::Vector2 => "Vec2",
        SettingValueKind::Vector3 => "Vec3",
        SettingValueKind::Vector4 => "Vec4",
        SettingValueKind::Color => "Color",
        SettingValueKind::Enum => "Enum",
        SettingValueKind::AssetReference => "AssetReference",
        SettingValueKind::NameReference => "NameReference",
    }
}

fn parse_kind_name(name: &str) -> Option<SettingValueKind> {
    match name {
        "Bool" => Some(SettingValueKind::Bool),
        "I32" => Some(SettingValueKind::Int),
        "U32" => Some(SettingValueKind::UInt),
        "F32" => Some(SettingValueKind::Float),
        "Vec2" => Some(SettingValueKind::Vector2),
        "Vec3" => Some(SettingValueKind::Vector3),
        "Vec4" => Some(SettingValueKind::Vector4),
        "Color" => Some(SettingValueKind::Color),
        "Enum" => Some(SettingValueKind::Enum),
        "AssetReference" => Some(SettingValueKind::AssetReference),
        "NameReference" => Some(SettingValueKind::NameReference),
        _ => None,
    }
}

fn format_authored_setting_value(value: &SettingValue) -> String {
    match value {
        SettingValue::Bool(v) => v.to_string(),
        SettingValue::Int(v) | SettingValue::Enum(v) => v.to_string(),
        SettingValue::UInt(v) => v.to_string(),
        SettingValue::Float(v) => v.to_string(),
        SettingValue::Vector2(v) => format!("{}, {}", v.x, v.y),
        SettingValue::Vector3(v) => format!("{}, {}, {}", v.x, v.y, v.z),
        SettingValue::Vector4(v) => format!("{}, {}, {}, {}", v.x, v.y, v.z, v.w),
        SettingValue::Color(c) => format!("{}, {}, {}, {}", c.r(), c.g(), c.b(), c.a()),
        SettingValue::AssetReference(id) => id.to_string(),
        SettingValue::NameReference(name) => name.clone(),
    }
}

fn parse_csv_f32s<const N: usize>(raw: &str) -> Result<[f32; N], &'static str> {
    let trimmed = raw.trim().trim_start_matches('[').trim_end_matches(']');
    let parts: Vec<&str> = trimmed.split(',').map(str::trim).collect();
    if parts.len() != N {
        return Err("unexpected component count");
    }
    let mut out = [0.0_f32; N];
    for (slot, part) in out.iter_mut().zip(parts) {
        let value = part.parse::<f32>().map_err(|_| "invalid float component")?;
        if !value.is_finite() {
            return Err("float component must be finite");
        }
        *slot = value;
    }
    Ok(out)
}

fn parse_authored_setting_value(kind: SettingValueKind, raw: &str) -> Result<SettingValue, &'static str> {
    let trimmed = raw.trim();
    let value = match kind {
        SettingValueKind::Bool => SettingValue::Bool(trimmed.parse::<bool>().map_err(|_| "expected true or false")?),
        SettingValueKind::Int => SettingValue::Int(trimmed.parse::<i32>().map_err(|_| "expected a 32-bit integer")?),
        SettingValueKind::UInt => SettingValue::UInt(
            trimmed
                .parse::<u32>()
                .map_err(|_| "expected an unsigned 32-bit integer")?,
        ),
        SettingValueKind::Float => SettingValue::Float(trimmed.parse::<f32>().map_err(|_| "expected a float")?),
        SettingValueKind::Vector2 => {
            let [x, y] = parse_csv_f32s::<2>(trimmed)?;
            SettingValue::Vector2(Vector2::new(x, y))
        }
        SettingValueKind::Vector3 => {
            let [x, y, z] = parse_csv_f32s::<3>(trimmed)?;
            SettingValue::Vector3(Vector3::new(x, y, z))
        }
        SettingValueKind::Vector4 => {
            let [x, y, z, w] = parse_csv_f32s::<4>(trimmed)?;
            SettingValue::Vector4(Vector4::new(x, y, z, w))
        }
        SettingValueKind::Color => {
            let [r, g, b, a] = parse_csv_f32s::<4>(trimmed)?;
            SettingValue::Color(Color::try_new(r, g, b, a).ok_or("color channels must lie in 0..=1")?)
        }
        SettingValueKind::Enum => {
            SettingValue::Enum(trimmed.parse::<i32>().map_err(|_| "expected an enum integer value")?)
        }
        SettingValueKind::AssetReference => {
            let id = if trimmed.is_empty() {
                AssetId::NIL
            } else {
                trimmed.parse::<AssetId>().map_err(|_| "expected a valid asset UUID")?
            };
            SettingValue::AssetReference(id)
        }
        SettingValueKind::NameReference => SettingValue::NameReference(raw.to_owned()),
    };
    check_setting_value(&value).map_err(|_| "setting value is out of range or non-finite")?;
    Ok(value)
}

struct FeatureEnabledField;

impl DescriptorFieldGroup for FeatureEnabledField {
    type Value = BTreeMap<String, bool>;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![desc::field_descriptor!(
            field,
            _display,
            desc::FieldType::Array {
                element: Box::new(desc::FieldType::Table {
                    fields: vec![
                        desc::field_descriptor!("FeatureId", "Feature ID", desc::FieldType::String),
                        desc::field_descriptor!("Enabled", "Enabled", desc::FieldType::Bool),
                    ],
                }),
            },
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        let items = value
            .iter()
            .map(|(feature_id, enabled)| {
                let mut entry = Table::new();
                entry.insert("FeatureId".to_owned(), feature_id.encode_field());
                entry.insert("Enabled".to_owned(), enabled.encode_field());
                Value::Table(entry)
            })
            .collect();
        table.insert(field.to_owned(), Value::Array(items));
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let Some(value) = table.get(field) else {
            return Ok(BTreeMap::new());
        };
        let Some(items) = value.as_array() else {
            return Err(acacia_node::node_component::field_error(
                component,
                field,
                "must be an array of { FeatureId, Enabled } tables",
            ));
        };
        let mut map = BTreeMap::new();
        for (index, item) in items.iter().enumerate() {
            let Some(entry) = item.as_table() else {
                return Err(acacia_node::node_component::field_error(
                    component,
                    field,
                    format!("element {index} must be a table"),
                ));
            };
            let feature_id = match entry.get("FeatureId") {
                Some(raw) => String::decode_field(component, field, raw)?,
                None => String::new(),
            };
            if feature_id.trim().is_empty() {
                return Err(acacia_node::node_component::field_error(
                    component,
                    field,
                    format!("element {index} FeatureId must not be empty"),
                ));
            }
            let enabled = match entry.get("Enabled") {
                Some(raw) => bool::decode_field(component, field, raw)?,
                None => false,
            };
            map.insert(feature_id, enabled);
        }
        Ok(map)
    }
}

struct FeatureSettingsField;

impl DescriptorFieldGroup for FeatureSettingsField {
    type Value = BTreeMap<String, BTreeMap<String, SettingValue>>;

    fn group_fields(field: &str, _display: &str) -> Vec<desc::FieldDescriptor> {
        vec![desc::field_descriptor!(
            field,
            _display,
            desc::FieldType::Array {
                element: Box::new(desc::FieldType::Table {
                    fields: vec![
                        desc::field_descriptor!("FeatureId", "Feature ID", desc::FieldType::String),
                        desc::field_descriptor!("Key", "Key", desc::FieldType::String),
                        desc::field_descriptor!(
                            "Kind",
                            "Kind",
                            desc::enum_field_type!(vec![
                                "Bool".to_owned(),
                                "I32".to_owned(),
                                "U32".to_owned(),
                                "F32".to_owned(),
                                "Vec2".to_owned(),
                                "Vec3".to_owned(),
                                "Vec4".to_owned(),
                                "Color".to_owned(),
                                "Enum".to_owned(),
                                "AssetReference".to_owned(),
                                "NameReference".to_owned(),
                            ]),
                        ),
                        desc::field_descriptor!("Value", "Value", desc::FieldType::String),
                    ],
                }),
            },
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut Table) {
        let mut items = Vec::new();
        for (feature_id, settings) in value {
            for (key, setting_value) in settings {
                let mut entry = Table::new();
                entry.insert("FeatureId".to_owned(), feature_id.encode_field());
                entry.insert("Key".to_owned(), key.encode_field());
                entry.insert(
                    "Kind".to_owned(),
                    Value::String(kind_name(setting_value.kind()).to_owned()),
                );
                entry.insert(
                    "Value".to_owned(),
                    Value::String(format_authored_setting_value(setting_value)),
                );
                items.push(Value::Table(entry));
            }
        }
        table.insert(field.to_owned(), Value::Array(items));
    }

    fn decode_group(component: &str, field: &str, table: &Table) -> Result<Self::Value, NodeError> {
        let Some(value) = table.get(field) else {
            return Ok(BTreeMap::new());
        };
        let Some(items) = value.as_array() else {
            return Err(acacia_node::node_component::field_error(
                component,
                field,
                "must be an array of { FeatureId, Key, Kind, Value } tables",
            ));
        };
        let mut map: BTreeMap<String, BTreeMap<String, SettingValue>> = BTreeMap::new();
        for (index, item) in items.iter().enumerate() {
            let Some(entry) = item.as_table() else {
                return Err(acacia_node::node_component::field_error(
                    component,
                    field,
                    format!("element {index} must be a table"),
                ));
            };
            let feature_id = match entry.get("FeatureId") {
                Some(raw) => String::decode_field(component, field, raw)?,
                None => String::new(),
            };
            if feature_id.trim().is_empty() {
                return Err(acacia_node::node_component::field_error(
                    component,
                    field,
                    format!("element {index} FeatureId must not be empty"),
                ));
            }
            let key = match entry.get("Key") {
                Some(raw) => String::decode_field(component, field, raw)?,
                None => String::new(),
            };
            if key.trim().is_empty() {
                return Err(acacia_node::node_component::field_error(
                    component,
                    field,
                    format!("element {index} Key must not be empty"),
                ));
            }
            let kind_str = match entry.get("Kind") {
                Some(raw) => String::decode_field(component, field, raw)?,
                None => String::new(),
            };
            let Some(kind) = parse_kind_name(&kind_str) else {
                return Err(acacia_node::node_component::field_error(
                    component,
                    field,
                    format!("element {index} has unknown setting Kind '{kind_str}'"),
                ));
            };
            let raw_value = match entry.get("Value") {
                Some(raw) => String::decode_field(component, field, raw)?,
                None => String::new(),
            };
            let parsed = parse_authored_setting_value(kind, &raw_value).map_err(|reason| {
                acacia_node::node_component::field_error(
                    component,
                    field,
                    format!("element {index} Value is invalid for {kind_str}: {reason}"),
                )
            })?;
            map.entry(feature_id).or_default().insert(key, parsed);
        }
        Ok(map)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields, default)]
struct AuthoredCameraRenderOverrides {
    feature_enabled: Vec<AuthoredFeatureEnabledEntry>,
    feature_settings: Vec<AuthoredFeatureSettingEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct AuthoredFeatureEnabledEntry {
    feature_id: String,
    enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", deny_unknown_fields)]
struct AuthoredFeatureSettingEntry {
    feature_id: String,
    key: String,
    kind: String,
    value: String,
}

/// Per-camera render feature enablement and setting overrides shared across
/// 3D and 2D cameras.
///
/// Resolved per output with precedence `renderer < CameraRenderOverrides < Zone`:
/// overrides set on a camera supersede the camera's assigned renderer, and
/// active spatial zones supersede the camera overrides.
#[derive(Debug, Clone, Default, PartialEq, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.render.CameraRenderOverrides",
    display = "Camera Render Overrides",
    category = Rendering,
    dimension = Any,
    icon = acacia_node::EditorIcons::CAMERA
)]
#[component(clone = copy, enableable)]
pub struct CameraRenderOverrides {
    #[node_component(rename = "FeatureEnabled", group = FeatureEnabledField)]
    pub(crate) feature_enabled: BTreeMap<String, bool>,
    #[node_component(rename = "FeatureSettings", group = FeatureSettingsField)]
    pub(crate) feature_settings: BTreeMap<String, BTreeMap<String, SettingValue>>,
}

impl Serialize for CameraRenderOverrides {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let authored = AuthoredCameraRenderOverrides {
            feature_enabled: self
                .feature_enabled
                .iter()
                .map(|(feature_id, enabled)| AuthoredFeatureEnabledEntry {
                    feature_id: feature_id.clone(),
                    enabled: *enabled,
                })
                .collect(),
            feature_settings: self
                .feature_settings
                .iter()
                .flat_map(|(feature_id, settings)| {
                    settings.iter().map(move |(key, value)| AuthoredFeatureSettingEntry {
                        feature_id: feature_id.clone(),
                        key: key.clone(),
                        kind: kind_name(value.kind()).to_owned(),
                        value: format_authored_setting_value(value),
                    })
                })
                .collect(),
        };
        authored.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for CameraRenderOverrides {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let authored = AuthoredCameraRenderOverrides::deserialize(deserializer)?;
        let mut overrides = Self::default();
        for entry in authored.feature_enabled {
            check_feature_id(&entry.feature_id).map_err(serde::de::Error::custom)?;
            overrides.feature_enabled.insert(entry.feature_id, entry.enabled);
        }
        for entry in authored.feature_settings {
            check_feature_id(&entry.feature_id).map_err(serde::de::Error::custom)?;
            check_setting_key(&entry.key).map_err(serde::de::Error::custom)?;
            let kind = parse_kind_name(&entry.kind)
                .ok_or_else(|| serde::de::Error::custom(format!("unknown setting Kind '{}'", entry.kind)))?;
            let value = parse_authored_setting_value(kind, &entry.value).map_err(serde::de::Error::custom)?;
            overrides
                .feature_settings
                .entry(entry.feature_id)
                .or_default()
                .insert(entry.key, value);
        }
        Ok(overrides)
    }
}

impl CameraRenderOverrides {
    /// Returns `true` when neither feature enablement nor feature setting overrides are set.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.feature_enabled.is_empty() && self.feature_settings.is_empty()
    }

    /// Returns the camera's explicit enabled override for `feature_id`, if set.
    #[must_use]
    pub fn feature_enabled(&self, feature_id: &str) -> Option<bool> {
        self.feature_enabled.get(feature_id).copied()
    }

    /// Override whether `feature_id` runs for this camera.
    pub fn set_feature_enabled(&mut self, feature_id: impl Into<String>, enabled: bool) {
        self.feature_enabled.insert(feature_id.into(), enabled);
    }

    /// Clear the camera's enabled override for `feature_id`, returning `true` if one was present.
    pub fn clear_feature_enabled(&mut self, feature_id: &str) -> bool {
        self.feature_enabled.remove(feature_id).is_some()
    }

    /// Returns the camera's setting override for `(feature_id, key)`, if set.
    #[must_use]
    pub fn feature_setting(&self, feature_id: &str, key: &str) -> Option<&SettingValue> {
        self.feature_settings.get(feature_id)?.get(key)
    }

    /// Override one setting of `feature_id` for this camera.
    pub fn set_feature_setting(&mut self, feature_id: impl Into<String>, key: impl Into<String>, value: SettingValue) {
        self.feature_settings
            .entry(feature_id.into())
            .or_default()
            .insert(key.into(), value);
    }

    /// Clear one setting override of `feature_id`, returning `true` if it was present.
    pub fn clear_feature_setting(&mut self, feature_id: &str, key: &str) -> bool {
        let Some(settings) = self.feature_settings.get_mut(feature_id) else {
            return false;
        };
        let removed = settings.remove(key).is_some();
        if settings.is_empty() {
            self.feature_settings.remove(feature_id);
        }
        removed
    }

    /// Clear every feature enablement and setting override on this component.
    pub fn clear_all(&mut self) {
        self.feature_enabled.clear();
        self.feature_settings.clear();
    }
}

/// Apply a validated feature enablement override to `overrides`.
pub fn apply_set_feature_enabled(overrides: &mut CameraRenderOverrides, feature_id: String, enabled: bool) {
    overrides.set_feature_enabled(feature_id, enabled);
}

/// Clear a validated feature enablement override on `overrides`.
pub fn apply_clear_feature_enabled(overrides: &mut CameraRenderOverrides, feature_id: &str) -> bool {
    overrides.clear_feature_enabled(feature_id)
}

/// Apply a validated feature setting override to `overrides`.
pub fn apply_set_feature_setting(
    overrides: &mut CameraRenderOverrides,
    feature_id: String,
    key: String,
    value: SettingValue,
) {
    overrides.set_feature_setting(feature_id, key, value);
}

/// Clear a validated feature setting override on `overrides`.
pub fn apply_clear_feature_setting(overrides: &mut CameraRenderOverrides, feature_id: &str, key: &str) -> bool {
    overrides.clear_feature_setting(feature_id, key)
}

/// Clear all overrides on `overrides`.
pub fn apply_clear_all(overrides: &mut CameraRenderOverrides) {
    overrides.clear_all();
}

/// Compare two [`CameraRenderOverrides`] using bit-exact float comparisons so
/// non-finite values still converge when mirroring camera components.
#[must_use]
pub fn camera_render_overrides_bit_eq(a: &CameraRenderOverrides, b: &CameraRenderOverrides) -> bool {
    if a.feature_enabled != b.feature_enabled || a.feature_settings.len() != b.feature_settings.len() {
        return false;
    }
    a.feature_settings
        .iter()
        .zip(&b.feature_settings)
        .all(|((fa, sa), (fb, sb))| {
            fa == fb
                && sa.len() == sb.len()
                && sa
                    .iter()
                    .zip(sb)
                    .all(|((ka, va), (kb, vb))| ka == kb && setting_value_bit_eq(va, vb))
        })
}

fn setting_value_bit_eq(a: &SettingValue, b: &SettingValue) -> bool {
    match (a, b) {
        (SettingValue::Bool(a), SettingValue::Bool(b)) => a == b,
        (SettingValue::Int(a), SettingValue::Int(b)) => a == b,
        (SettingValue::UInt(a), SettingValue::UInt(b)) => a == b,
        (SettingValue::Float(a), SettingValue::Float(b)) => a.to_bits() == b.to_bits(),
        (SettingValue::Vector2(a), SettingValue::Vector2(b)) => {
            a.x.to_bits() == b.x.to_bits() && a.y.to_bits() == b.y.to_bits()
        }
        (SettingValue::Vector3(a), SettingValue::Vector3(b)) => {
            a.x.to_bits() == b.x.to_bits() && a.y.to_bits() == b.y.to_bits() && a.z.to_bits() == b.z.to_bits()
        }
        (SettingValue::Vector4(a), SettingValue::Vector4(b)) => {
            a.x.to_bits() == b.x.to_bits()
                && a.y.to_bits() == b.y.to_bits()
                && a.z.to_bits() == b.z.to_bits()
                && a.w.to_bits() == b.w.to_bits()
        }
        (SettingValue::Color(a), SettingValue::Color(b)) => {
            a.r().to_bits() == b.r().to_bits()
                && a.g().to_bits() == b.g().to_bits()
                && a.b().to_bits() == b.b().to_bits()
                && a.a().to_bits() == b.a().to_bits()
        }
        (SettingValue::Enum(a), SettingValue::Enum(b)) => a == b,
        (SettingValue::AssetReference(a), SettingValue::AssetReference(b)) => a == b,
        (SettingValue::NameReference(a), SettingValue::NameReference(b)) => a == b,
        _ => false,
    }
}

/// Active output's [`CameraRenderOverrides`], installed by the render driver for
/// the current camera output.
#[derive(Debug, Clone, Default)]
pub struct CurrentCameraRenderOverrides(pub CameraRenderOverrides);

impl Resource for CurrentCameraRenderOverrides {}

/// Read the active output's [`CameraRenderOverrides`], falling back to an
/// enabled component on [`CurrentRenderCamera::entity`] when a test invokes a
/// feature outside the frame driver.
#[must_use]
pub fn current_camera_render_overrides(world: &World) -> Option<CameraRenderOverrides> {
    if let Some(current) = world.get_resource::<CurrentCameraRenderOverrides>() {
        return (!current.0.is_empty()).then(|| current.0.clone());
    }
    let entity = world.get_resource::<CurrentRenderCamera>()?.entity?;
    world
        .query_one::<&CameraRenderOverrides, acacia_ecs::Active, ()>(entity)
        .filter(|overrides| !overrides.get().is_empty())
        .map(|overrides| overrides.get().clone())
}

/// World-owned cache of feature instances reconstructed for non-dynamic
/// [`CameraRenderOverrides`] setting overrides, avoiding per-frame GPU pipeline
/// rebuilds. A frame that looks instances up keeps only those it looked up,
/// so a setting that changes every frame holds one instance, not one per
/// value. Cleared whenever renderers are reassembled.
#[derive(Default)]
pub struct CameraOverrideFeatureCache {
    entries: Vec<CachedOverrideFeature>,
}

/// One reconstructed instance: its feature id, camera kind and encoded
/// settings, and whether the frame under way looked it up.
struct CachedOverrideFeature {
    id: String,
    kind: CameraSourceKind,
    encoded: Vec<u8>,
    feature: Arc<dyn NativeRenderFeature>,
    used: bool,
}

impl Resource for CameraOverrideFeatureCache {}

impl CameraOverrideFeatureCache {
    pub(crate) fn get(
        &mut self,
        id: &str,
        kind: CameraSourceKind,
        encoded: &[u8],
    ) -> Option<Arc<dyn NativeRenderFeature>> {
        let entry = self
            .entries
            .iter_mut()
            .find(|entry| entry.id == id && entry.kind == kind && entry.encoded == encoded)?;
        entry.used = true;
        Some(Arc::clone(&entry.feature))
    }

    /// Hold `feature` for a lookup that missed.
    pub(crate) fn insert(
        &mut self,
        id: String,
        kind: CameraSourceKind,
        encoded: Vec<u8>,
        feature: Arc<dyn NativeRenderFeature>,
    ) {
        self.entries.push(CachedOverrideFeature {
            id,
            kind,
            encoded,
            feature,
            used: true,
        });
    }

    /// End a frame: one that looked instances up forgets each it did not.
    /// A frame that did not render, or rendered no setting override, looked
    /// nothing up and keeps them all, so a redraw after it builds nothing.
    fn end_frame(&mut self) {
        if self.entries.iter().any(|entry| entry.used) {
            self.entries.retain_mut(|entry| std::mem::take(&mut entry.used));
        }
    }
}

/// Frame-end step: forget the override instances the frame's outputs did
/// not use.
pub(crate) fn end_camera_override_frame(world: &mut World) {
    if let Some(mut cache) = world.get_resource_mut::<CameraOverrideFeatureCache>() {
        cache.end_frame();
    }
}

/// Register the derived `"acacia.render.CameraRenderOverrides"` node descriptor.
pub fn register_camera_render_overrides_descriptor(registry: &mut NodeComponentRegistry) {
    if registry.get_by_name("CameraRenderOverrides").is_some() {
        return;
    }
    registry.register_custom(CameraRenderOverrides::node_component_registration());
}

#[cfg(test)]
#[path = "tests/camera_overrides/mod.rs"]
mod tests;
