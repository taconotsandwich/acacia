use acacia_api_desc::{ComponentDescriptor, FieldType};

use super::{ScriptBehaviorEntry, DISABLED_COMPONENT_KEY};

pub(super) fn ensure_component_table<'a>(
    components: &'a mut toml::Table,
    name: &str,
) -> &'a mut toml::Table {
    let entry = components
        .entry(name.to_string())
        .or_insert_with(|| toml::Value::Table(toml::Table::new()));
    if !entry.is_table() {
        *entry = toml::Value::Table(toml::Table::new());
    }
    entry
        .as_table_mut()
        .expect("component entry was just ensured to be a table")
}

pub(super) fn node_components_active(components: &toml::Table) -> bool {
    if components.contains_key(DISABLED_COMPONENT_KEY) {
        return false;
    }
    true
}

pub(super) fn normalize_active_components(components: &mut toml::Table, active: bool) {
    if active {
        components.remove(DISABLED_COMPONENT_KEY);
    } else {
        components.insert(
            DISABLED_COMPONENT_KEY.to_string(),
            toml::Value::Table(toml::Table::new()),
        );
    }
}

pub(super) fn component_default_table(descriptor: &ComponentDescriptor) -> toml::Table {
    let mut table = toml::Table::new();
    for field in &descriptor.fields {
        if !field.visibility.serializable {
            continue;
        }

        let value = field
            .default_value
            .as_ref()
            .and_then(|value| descriptor_value_to_toml(&value.0))
            .or_else(|| field_type_default_toml(&field.ty));
        if let Some(value) = value {
            table.insert(field.name.clone(), value);
        }
    }
    table
}

/// Build the initial TOML table written when a script is attached, seeded from
/// the behaviour's field descriptors. Only editor-visible fields that declare a
/// default are written; absent defaults render via field-type defaults later.
pub(super) fn seed_script_table(behavior: &ScriptBehaviorEntry) -> toml::Table {
    let mut table = toml::Table::new();
    for field in behavior.editor_visible_fields() {
        if let Some(value) = field
            .default_value
            .as_ref()
            .and_then(|value| descriptor_value_to_toml(&value.0))
        {
            table.insert(field.name.clone(), value);
        }
    }
    table
}

fn descriptor_value_to_toml(value: &serde_json::Value) -> Option<toml::Value> {
    match value {
        serde_json::Value::Null => None,
        serde_json::Value::Bool(value) => Some(toml::Value::Boolean(*value)),
        serde_json::Value::Number(value) => value
            .as_i64()
            .map(toml::Value::Integer)
            .or_else(|| value.as_f64().map(toml::Value::Float)),
        serde_json::Value::String(value) => Some(toml::Value::String(value.clone())),
        serde_json::Value::Array(values) => Some(toml::Value::Array(
            values.iter().filter_map(descriptor_value_to_toml).collect(),
        )),
        serde_json::Value::Object(values) => {
            let mut table = toml::Table::new();
            for (key, value) in values {
                if let Some(value) = descriptor_value_to_toml(value) {
                    table.insert(key.clone(), value);
                }
            }
            Some(toml::Value::Table(table))
        }
    }
}

fn field_type_default_toml(ty: &FieldType) -> Option<toml::Value> {
    match ty {
        FieldType::Bool => Some(toml::Value::Boolean(false)),
        FieldType::I32 | FieldType::I64 | FieldType::U32 | FieldType::U64 => {
            Some(toml::Value::Integer(0))
        }
        FieldType::F32 | FieldType::F64 => Some(toml::Value::Float(0.0)),
        FieldType::String => Some(toml::Value::String(String::new())),
        FieldType::Vec2 => Some(toml::Value::Array(vec![
            toml::Value::Float(0.0),
            toml::Value::Float(0.0),
        ])),
        FieldType::Vec3 => Some(toml::Value::Array(vec![
            toml::Value::Float(0.0),
            toml::Value::Float(0.0),
            toml::Value::Float(0.0),
        ])),
        FieldType::Vec4 => Some(toml::Value::Array(vec![
            toml::Value::Float(0.0),
            toml::Value::Float(0.0),
            toml::Value::Float(0.0),
            toml::Value::Float(0.0),
        ])),
        FieldType::Quat => Some(toml::Value::Array(vec![
            toml::Value::Float(0.0),
            toml::Value::Float(0.0),
            toml::Value::Float(0.0),
            toml::Value::Float(1.0),
        ])),
        FieldType::Color => Some(toml::Value::Array(vec![
            toml::Value::Float(0.0),
            toml::Value::Float(0.0),
            toml::Value::Float(0.0),
            toml::Value::Float(1.0),
        ])),
        FieldType::Enum { variants } => variants
            .first()
            .cloned()
            .map(toml::Value::String)
            .or_else(|| Some(toml::Value::String(String::new()))),
        FieldType::AssetRef { .. } | FieldType::EntityRef | FieldType::ComponentRef { .. } => {
            Some(toml::Value::String(String::new()))
        }
        FieldType::Table { fields } => {
            let mut table = toml::Table::new();
            for field in fields {
                if !field.visibility.serializable {
                    continue;
                }
                let value = field
                    .default_value
                    .as_ref()
                    .and_then(|value| descriptor_value_to_toml(&value.0))
                    .or_else(|| field_type_default_toml(&field.ty));
                if let Some(value) = value {
                    table.insert(field.name.clone(), value);
                }
            }
            Some(toml::Value::Table(table))
        }
        FieldType::Array { .. } => Some(toml::Value::Array(Vec::new())),
        FieldType::Bytes | FieldType::Custom { .. } => None,
    }
}
