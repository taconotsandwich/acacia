//! Feature and renderer settings: the fields a package describes them with,
//! an authored settings table read against its [`SettingSchema`] into a
//! [`SettingBlock`], the table a block writes back, and the typed reads a
//! feature's `apply_settings` makes from it.

use std::sync::Arc;

use acacia_binary::{Table, Value};
use acacia_core::{
    AssetId, Color, SettingBlend, SettingBlock, SettingEnumValue, SettingField, SettingOverride, SettingRange,
    SettingSchema, SettingValue, SettingValueKind,
};

/// A `Bool` setting called `name` that defaults to `default`.
#[must_use]
pub fn bool_field(name: &str, default: bool) -> SettingField {
    field(name, SettingValue::Bool(default), SettingBlend::Step, None)
}

/// A `U32` setting called `name` that defaults to `default`, from `min` up
/// to `max` or with no bound above.
#[must_use]
pub fn u32_field(name: &str, default: u32, min: u32, max: Option<u32>) -> SettingField {
    let range = SettingRange {
        min: Some(f64::from(min)),
        max: max.map(f64::from),
    };
    field(name, SettingValue::U32(default), SettingBlend::Step, Some(range))
}

/// An `F32` setting called `name` that defaults to `default`, within the
/// bounds given. It blends by `Lerp`, so a zone override may blend it.
#[must_use]
pub fn f32_field(name: &str, default: f32, min: Option<f32>, max: Option<f32>) -> SettingField {
    let range = (min.is_some() || max.is_some()).then(|| SettingRange {
        min: min.map(f64::from),
        max: max.map(f64::from),
    });
    field(name, SettingValue::F32(default), SettingBlend::Lerp, range)
}

/// An `Enum` setting called `name` whose members are `members`, valued by
/// their place from 0, that defaults to the member valued `default`.
#[must_use]
pub fn enum_field(name: &str, default: i32, members: &[&str]) -> SettingField {
    let mut field = field(name, SettingValue::Enum(default), SettingBlend::Step, None);
    field.enum_values = (0..)
        .zip(members)
        .map(|(value, member)| SettingEnumValue::new(*member, value))
        .collect();
    field
}

/// An `AssetReference` setting called `name` to an asset of type
/// `asset_type`, that defaults to no asset.
#[must_use]
pub fn asset_field(name: &str, asset_type: &str) -> SettingField {
    let mut field = field(
        name,
        SettingValue::AssetReference(AssetId::NIL),
        SettingBlend::Step,
        None,
    );
    field.asset_type = Some(asset_type.to_owned());
    field
}

fn field(name: &str, default_value: SettingValue, blend: SettingBlend, range: Option<SettingRange>) -> SettingField {
    let label = name
        .split('_')
        .map(|word| {
            let mut chars = word.chars();
            chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect::<String>())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ");
    SettingField {
        name: name.to_owned(),
        value_kind: default_value.kind(),
        default_value,
        blend,
        label,
        units: String::new(),
        range,
        enum_values: Vec::new(),
        asset_type: None,
        name_scope: None,
        former_names: Vec::new(),
    }
}

use super::FeatureSettingError;

/// `table` read against `schema`. Each key names a field of the schema,
/// current or former, and holds a value of its kind within its rules; the
/// block marks those fields as set, and every field the table leaves out
/// holds its default. An `F32` field reads an integer too, and an
/// `AssetReference` field reads an empty string as no asset.
pub fn settings_block(schema: &Arc<SettingSchema>, table: &Table) -> Result<SettingBlock, FeatureSettingError> {
    let mut block = SettingBlock::new(Arc::clone(schema)).map_err(|error| invalid(schema, "", error.message))?;
    for (key, value) in table {
        let Some(index) = schema.field_index(key) else {
            return Err(FeatureSettingError::UnknownSetting {
                schema: schema.type_name.clone(),
                key: key.clone(),
            });
        };
        let kind = schema.fields[index].value_kind;
        let value =
            read_value(kind, value).ok_or_else(|| invalid(schema, key, format!("expected a {kind:?} value")))?;
        block
            .set(key, SettingOverride { overrides: true, value })
            .map_err(|error| invalid(schema, key, error.message))?;
    }
    Ok(block)
}

/// The table `block` reads back from through [`settings_block`]: every
/// field of its schema under its current name, set or not.
pub fn settings_table(block: &SettingBlock) -> Result<Table, FeatureSettingError> {
    let schema = block.schema();
    schema
        .fields
        .iter()
        .zip(block.values())
        .map(|(field, value)| {
            let encoded = match &value.value {
                SettingValue::Bool(value) => Value::Boolean(*value),
                SettingValue::I32(value) | SettingValue::Enum(value) => Value::Integer(i64::from(*value)),
                SettingValue::U32(value) => Value::Integer(i64::from(*value)),
                SettingValue::F32(value) => Value::Float(f64::from(*value)),
                SettingValue::AssetReference(id) if *id == AssetId::NIL => Value::String(String::new()),
                SettingValue::AssetReference(id) => Value::String(id.to_string()),
                SettingValue::NameReference(name) => Value::String(name.clone()),
                SettingValue::Vec2(value) => encode(schema, &field.name, value)?,
                SettingValue::Vec3(value) => encode(schema, &field.name, value)?,
                SettingValue::Vec4(value) => encode(schema, &field.name, value)?,
                SettingValue::Color(value) => encode(schema, &field.name, value)?,
            };
            Ok((field.name.clone(), encoded))
        })
        .collect()
}

/// The `Bool` setting called `name`.
pub fn setting_bool(block: &SettingBlock, name: &str) -> Result<bool, FeatureSettingError> {
    read(block, name, |value| match value {
        SettingValue::Bool(value) => Some(value),
        _ => None,
    })
}

/// The `I32` setting called `name`.
pub fn setting_i32(block: &SettingBlock, name: &str) -> Result<i32, FeatureSettingError> {
    read(block, name, |value| match value {
        SettingValue::I32(value) => Some(value),
        _ => None,
    })
}

/// The `U32` setting called `name`.
pub fn setting_u32(block: &SettingBlock, name: &str) -> Result<u32, FeatureSettingError> {
    read(block, name, |value| match value {
        SettingValue::U32(value) => Some(value),
        _ => None,
    })
}

/// The `F32` setting called `name`.
pub fn setting_f32(block: &SettingBlock, name: &str) -> Result<f32, FeatureSettingError> {
    read(block, name, |value| match value {
        SettingValue::F32(value) => Some(value),
        _ => None,
    })
}

/// The value of the `Enum` setting called `name`.
pub fn setting_enum(block: &SettingBlock, name: &str) -> Result<i32, FeatureSettingError> {
    read(block, name, |value| match value {
        SettingValue::Enum(value) => Some(value),
        _ => None,
    })
}

/// The asset the `AssetReference` setting called `name` names, if any.
pub fn setting_asset(block: &SettingBlock, name: &str) -> Result<Option<AssetId>, FeatureSettingError> {
    read(block, name, |value| match value {
        SettingValue::AssetReference(id) => Some((id != AssetId::NIL).then_some(id)),
        _ => None,
    })
}

fn read<T>(
    block: &SettingBlock,
    name: &str,
    extract: impl FnOnce(SettingValue) -> Option<T>,
) -> Result<T, FeatureSettingError> {
    let schema = block.schema();
    let value = block.get(name).map_err(|_| FeatureSettingError::UnknownSetting {
        schema: schema.type_name.clone(),
        key: name.to_owned(),
    })?;
    let kind = value.value.kind();
    extract(value.value).ok_or_else(|| FeatureSettingError::InvalidValue {
        schema: schema.type_name.clone(),
        key: name.to_owned(),
        reason: format!("the field holds a {kind:?} value"),
    })
}

fn read_value(kind: SettingValueKind, value: &Value) -> Option<SettingValue> {
    match kind {
        SettingValueKind::Bool => value.as_bool().map(SettingValue::Bool),
        SettingValueKind::I32 => integer(value).map(SettingValue::I32),
        SettingValueKind::U32 => value
            .as_integer()
            .and_then(|value| u32::try_from(value).ok())
            .map(SettingValue::U32),
        SettingValueKind::F32 => value
            .as_float()
            .map(|value| value as f32)
            .or_else(|| value.as_integer().map(|value| value as f32))
            .map(SettingValue::F32),
        SettingValueKind::Enum => integer(value).map(SettingValue::Enum),
        SettingValueKind::AssetReference => match value.as_str()? {
            "" => Some(SettingValue::AssetReference(AssetId::NIL)),
            id => id.parse().ok().map(SettingValue::AssetReference),
        },
        SettingValueKind::NameReference => value.as_str().map(|name| SettingValue::NameReference(name.to_owned())),
        SettingValueKind::Vec2 => decode::<acacia_core::Vector2>(value).map(SettingValue::Vec2),
        SettingValueKind::Vec3 => decode::<acacia_core::Vector3>(value).map(SettingValue::Vec3),
        SettingValueKind::Vec4 => decode::<acacia_core::Vector4>(value).map(SettingValue::Vec4),
        SettingValueKind::Color => decode::<Color>(value).map(SettingValue::Color),
    }
}

fn integer(value: &Value) -> Option<i32> {
    value.as_integer().and_then(|value| i32::try_from(value).ok())
}

fn decode<T: serde::de::DeserializeOwned>(value: &Value) -> Option<T> {
    acacia_binary::from_value(value.clone()).ok()
}

fn encode<T: serde::Serialize>(schema: &SettingSchema, key: &str, value: &T) -> Result<Value, FeatureSettingError> {
    acacia_binary::to_value(value).map_err(|error| FeatureSettingError::InvalidValue {
        schema: schema.type_name.clone(),
        key: key.to_owned(),
        reason: error.to_string(),
    })
}

fn invalid(schema: &SettingSchema, key: &str, reason: String) -> FeatureSettingError {
    FeatureSettingError::InvalidValue {
        schema: schema.type_name.clone(),
        key: key.to_owned(),
        reason,
    }
}

#[cfg(test)]
#[path = "../tests/config/settings/mod.rs"]
mod tests;
