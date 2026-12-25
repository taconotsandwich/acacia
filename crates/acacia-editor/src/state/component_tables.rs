use acacia_api_desc::{ComponentDescriptor, DescriptorValue, FieldType};

use super::{DISABLED_COMPONENT_KEY, ScriptBehaviorEntry};

pub(super) fn ensure_component_table<'a>(
    components: &'a mut acacia_binary::Table,
    name: &str,
) -> &'a mut acacia_binary::Table {
    let entry = components
        .entry(name.to_string())
        .or_insert_with(|| acacia_binary::Value::Table(acacia_binary::Table::new()));
    if !entry.is_table() {
        *entry = acacia_binary::Value::Table(acacia_binary::Table::new());
    }
    entry
        .as_table_mut()
        .expect("component entry was just ensured to be a table")
}

pub(super) fn node_components_active(components: &acacia_binary::Table) -> bool {
    !components.contains_key(DISABLED_COMPONENT_KEY)
}

pub fn normalize_active_components(components: &mut acacia_binary::Table, active: bool) {
    if active {
        components.remove(DISABLED_COMPONENT_KEY);
    } else {
        components.insert(
            DISABLED_COMPONENT_KEY.to_string(),
            acacia_binary::Value::Table(acacia_binary::Table::new()),
        );
    }
}

/// The table a component stores at its defaults. A field that declares no
/// default is one the component leaves unset, so it is left out: the zero of
/// its type would be a value of its own, as a mass override of 0 is.
pub(super) fn component_default_table(descriptor: &ComponentDescriptor) -> acacia_binary::Table {
    descriptor
        .fields
        .iter()
        .filter(|field| field.visibility.serializable)
        .filter_map(|field| {
            let default = descriptor_value_to_toml(&field.default_value.as_ref()?.0)?;
            Some((field.name.clone(), normalize_f32_for_type(&field.ty, &default)))
        })
        .collect()
}

/// Build the initial TOML table written when a script is attached, seeded from
/// the behaviour's field descriptors. Only editor-visible fields that declare a
/// default are written; absent defaults render via field-type defaults later.
pub(super) fn seed_script_table(behavior: &ScriptBehaviorEntry) -> acacia_binary::Table {
    let mut table = acacia_binary::Table::new();
    for field in behavior.editor_visible_fields() {
        if let Some(value) = field
            .default_value
            .as_ref()
            .and_then(|value| script_descriptor_value_to_toml(&value.0, &field.ty))
        {
            table.insert(field.name.clone(), value);
        }
    }
    table
}

pub(super) fn descriptor_value_to_toml(value: &serde_json::Value) -> Option<acacia_binary::Value> {
    descriptor_value_to_toml_inner(value, false, false)
}

/// What a field of an enum holds for its member at `index`: the value the enum
/// declares for it, or else the member's name.
pub(super) fn enum_member_value(variants: &[String], values: &[DescriptorValue], index: usize) -> acacia_binary::Value {
    values
        .get(index)
        .and_then(|value| descriptor_value_to_toml(&value.0))
        .unwrap_or_else(|| acacia_binary::Value::String(variants.get(index).cloned().unwrap_or_default()))
}

/// The member of the enum `ty` a field holding `value` stands for, when the
/// enum declares values.
pub(super) fn enum_member_name<'a>(ty: &'a FieldType, value: &acacia_binary::Value) -> Option<&'a str> {
    let FieldType::Enum { variants, values } = ty else {
        return None;
    };
    let index = values
        .iter()
        .position(|member| descriptor_value_to_toml(&member.0).as_ref() == Some(value))?;
    variants.get(index).map(String::as_str)
}

pub(super) fn script_descriptor_value_to_toml(
    value: &serde_json::Value,
    field_type: &FieldType,
) -> Option<acacia_binary::Value> {
    let converted = descriptor_value_to_toml_inner(value, false, matches!(field_type, FieldType::Array { .. }))?;
    Some(normalize_f32_for_type(field_type, &converted))
}

/// Normalize `f32`-backed scalars and vector/color components to their shortest
/// round-trip decimal `f64` without materializing omitted table keys, leaving
/// `FieldType::F64` values exact.
pub(super) fn normalize_f32_for_type(ty: &FieldType, value: &acacia_binary::Value) -> acacia_binary::Value {
    match (ty, value) {
        (FieldType::F32, acacia_binary::Value::Float(number)) => acacia_binary::f32_to_value(*number as f32),
        (FieldType::F32, acacia_binary::Value::Integer(number)) => acacia_binary::f32_to_value(*number as f32),
        (
            FieldType::Vec2 | FieldType::Vec3 | FieldType::Vec4 | FieldType::Quat | FieldType::Color,
            acacia_binary::Value::Array(items),
        ) => acacia_binary::Value::Array(
            items
                .iter()
                .map(|item| normalize_f32_for_type(&FieldType::F32, item))
                .collect(),
        ),
        (FieldType::Array { element }, acacia_binary::Value::Array(items)) => {
            acacia_binary::Value::Array(items.iter().map(|item| normalize_f32_for_type(element, item)).collect())
        }
        (FieldType::Table { fields }, acacia_binary::Value::Table(table)) => {
            let mut normalized = table.clone();
            for field in fields {
                if let Some(entry) = normalized.get(&field.name).cloned() {
                    normalized.insert(field.name.clone(), normalize_f32_for_type(&field.ty, &entry));
                }
            }
            acacia_binary::Value::Table(normalized)
        }
        _ => value.clone(),
    }
}

fn descriptor_value_to_toml_inner(
    value: &serde_json::Value,
    nested: bool,
    preserve_nested_nulls: bool,
) -> Option<acacia_binary::Value> {
    match value {
        serde_json::Value::Null => (nested && preserve_nested_nulls).then(toml_null_marker),
        serde_json::Value::Bool(value) => Some(acacia_binary::Value::Boolean(*value)),
        serde_json::Value::Number(value) => value
            .as_i64()
            .map(acacia_binary::Value::Integer)
            .or_else(|| value.as_u64().map(acacia_binary::Value::from_u64))
            .or_else(|| value.as_f64().map(acacia_binary::Value::Float)),
        serde_json::Value::String(value) => Some(acacia_binary::Value::String(value.clone())),
        serde_json::Value::Array(values) => Some(acacia_binary::Value::Array(
            values
                .iter()
                .filter_map(|value| descriptor_value_to_toml_inner(value, true, preserve_nested_nulls))
                .collect(),
        )),
        serde_json::Value::Object(values) => {
            let mut table = acacia_binary::Table::new();
            for (key, value) in values {
                if let Some(value) = descriptor_value_to_toml_inner(value, true, preserve_nested_nulls) {
                    table.insert(key.clone(), value);
                }
            }
            Some(acacia_binary::Value::Table(table))
        }
    }
}

fn toml_null_marker() -> acacia_binary::Value {
    let mut marker = acacia_binary::Table::new();
    marker.insert("__acacia_null".to_owned(), acacia_binary::Value::Boolean(true));
    acacia_binary::Value::Table(marker)
}

#[cfg(test)]
#[path = "../tests/state/component_tables/mod.rs"]
mod tests;
