use acacia_api_desc::{DescriptorValue, FieldType};

use super::component_tables::{descriptor_value_to_toml, enum_member_name};
use super::value_format::format_f32;

pub fn format_component_field(
    ty: &FieldType,
    stored: Option<&acacia_binary::Value>,
    default: Option<&DescriptorValue>,
) -> String {
    if let Some(value) = stored {
        format_component_value(ty, value)
    } else if let Some(default) = default {
        format_component_json(ty, &default.0)
    } else {
        String::new()
    }
}

/// The number a number field of type `ty` holds, `stored` or else its
/// `default`, at the full precision the text its row shows may round; empty
/// for a field that holds no number.
pub(crate) fn raw_number_field(
    ty: &FieldType,
    stored: Option<&acacia_binary::Value>,
    default: Option<&DescriptorValue>,
) -> String {
    let default = default.and_then(|default| {
        if matches!(ty, FieldType::F32 | FieldType::F64) {
            return default.0.as_f64().map(acacia_binary::Value::Float);
        }
        default
            .0
            .as_i64()
            .map(acacia_binary::Value::Integer)
            .or_else(|| default.0.as_u64().map(acacia_binary::u64_to_value))
            .or_else(|| default.0.as_f64().map(acacia_binary::Value::Float))
            .or_else(|| {
                default
                    .0
                    .as_str()
                    .map(|text| acacia_binary::Value::String(text.to_string()))
            })
    });
    stored
        .or(default.as_ref())
        .map(|value| raw_number_value(ty, value))
        .unwrap_or_default()
}

/// The number `value` holds as a field of type `ty`, at full precision: an
/// `F32`'s shortest decimal that reads back as the same `f32`. Empty when
/// `ty` is not a number type or `value` not a number.
pub(crate) fn raw_number_value(ty: &FieldType, value: &acacia_binary::Value) -> String {
    use acacia_binary::Value;
    match (ty, value) {
        (FieldType::F32, Value::Float(number)) => (*number as f32).to_string(),
        (FieldType::F64, Value::Float(number)) => number.to_string(),
        (FieldType::U64, value) => acacia_binary::value_to_u64(value)
            .map(|number| number.to_string())
            .unwrap_or_default(),
        (
            FieldType::F32
            | FieldType::F64
            | FieldType::I8
            | FieldType::I16
            | FieldType::I32
            | FieldType::I64
            | FieldType::U8
            | FieldType::U16
            | FieldType::U32,
            Value::Integer(number),
        ) => number.to_string(),
        _ => String::new(),
    }
}

/// A field's scalar or vector components are `f32`-origin (declared `F32`, or
/// packed into a `Vec2`/`Vec3`/`Vec4`/`Quat`/`Color`) when this is true. Those
/// values round-trip through an `f64` TOML/JSON slot, which surfaces long tails
/// of binary-conversion noise (e.g. FOV's `60.000003814697266`); format them
/// with the same fixed `{:.3}` precision the Transform fields use instead of
/// the bare `to_string()` other scalar types keep.
fn is_f32_valued(ty: &FieldType) -> bool {
    matches!(
        ty,
        FieldType::F32 | FieldType::Vec2 | FieldType::Vec3 | FieldType::Vec4 | FieldType::Quat | FieldType::Color
    )
}

pub fn format_component_value(ty: &FieldType, value: &acacia_binary::Value) -> String {
    if let Some(member) = enum_member_name(ty, value) {
        return member.to_string();
    }
    if matches!(ty, FieldType::AssetRef { .. }) && acacia_node::node_component::asset_reference_is_none(value) {
        return String::new();
    }
    if is_f32_valued(ty) {
        return match value.as_array() {
            Some(items) => items.iter().map(f32_value_string).collect::<Vec<_>>().join(", "),
            None => f32_value_string(value),
        };
    }
    scalar_value_string(value)
}

pub(super) fn scalar_value_string(value: &acacia_binary::Value) -> String {
    match value {
        acacia_binary::Value::String(text) => text.clone(),
        acacia_binary::Value::Integer(number) => number.to_string(),
        acacia_binary::Value::Float(number) => number.to_string(),
        acacia_binary::Value::Boolean(flag) => flag.to_string(),
        other => other.to_string(),
    }
}

/// Like [`scalar_value_string`] but formats a `Float` with the fixed `{:.3}`
/// Transform-field precision instead of the raw `f64` decimal expansion.
fn f32_value_string(value: &acacia_binary::Value) -> String {
    match value {
        acacia_binary::Value::Float(number) => format_f32(*number as f32),
        other => scalar_value_string(other),
    }
}

pub(crate) fn format_component_json(ty: &FieldType, value: &serde_json::Value) -> String {
    if let Some(member) =
        descriptor_value_to_toml(value).and_then(|value| enum_member_name(ty, &value).map(str::to_string))
    {
        return member;
    }
    if matches!(ty, FieldType::AssetRef { .. })
        && (value.as_i64() == Some(0)
            || value
                .as_str()
                .and_then(|value| value.parse::<acacia_core::AssetId>().ok())
                == Some(acacia_core::AssetId::NIL))
    {
        return String::new();
    }
    if is_f32_valued(ty) {
        return match value.as_array() {
            Some(items) => items.iter().map(f32_json_string).collect::<Vec<_>>().join(", "),
            None => f32_json_string(value),
        };
    }
    scalar_json_string(value)
}

fn scalar_json_string(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Number(number) => number.to_string(),
        serde_json::Value::Bool(flag) => flag.to_string(),
        serde_json::Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Like [`scalar_json_string`] but formats a `Number` with the fixed `{:.3}`
/// Transform-field precision instead of `serde_json`'s raw decimal expansion.
fn f32_json_string(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Number(number) => match number.as_f64() {
            Some(number) => format_f32(number as f32),
            None => scalar_json_string(value),
        },
        other => scalar_json_string(other),
    }
}
