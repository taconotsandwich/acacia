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
            .and_then(|value| script_descriptor_value_to_toml(&value.0, &field.ty))
        {
            table.insert(field.name.clone(), value);
        }
    }
    table
}

fn descriptor_value_to_toml(value: &serde_json::Value) -> Option<toml::Value> {
    descriptor_value_to_toml_inner(value, false, false)
}

fn script_descriptor_value_to_toml(
    value: &serde_json::Value,
    field_type: &FieldType,
) -> Option<toml::Value> {
    descriptor_value_to_toml_inner(value, false, matches!(field_type, FieldType::Array { .. }))
}

fn descriptor_value_to_toml_inner(
    value: &serde_json::Value,
    nested: bool,
    preserve_nested_nulls: bool,
) -> Option<toml::Value> {
    match value {
        serde_json::Value::Null => (nested && preserve_nested_nulls).then(toml_null_marker),
        serde_json::Value::Bool(value) => Some(toml::Value::Boolean(*value)),
        serde_json::Value::Number(value) => value
            .as_i64()
            .map(toml::Value::Integer)
            .or_else(|| value.as_f64().map(toml::Value::Float)),
        serde_json::Value::String(value) => Some(toml::Value::String(value.clone())),
        serde_json::Value::Array(values) => Some(toml::Value::Array(
            values
                .iter()
                .filter_map(|value| {
                    descriptor_value_to_toml_inner(value, true, preserve_nested_nulls)
                })
                .collect(),
        )),
        serde_json::Value::Object(values) => {
            let mut table = toml::Table::new();
            for (key, value) in values {
                if let Some(value) =
                    descriptor_value_to_toml_inner(value, true, preserve_nested_nulls)
                {
                    table.insert(key.clone(), value);
                }
            }
            Some(toml::Value::Table(table))
        }
    }
}

fn toml_null_marker() -> toml::Value {
    let mut marker = toml::Table::new();
    marker.insert("__acacia_null".to_owned(), toml::Value::Boolean(true));
    toml::Value::Table(marker)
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
        FieldType::Reference { .. } => Some(toml::Value::Integer(0)),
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

#[cfg(test)]
mod tests {
    use acacia_api_desc::FieldType;
    use acacia_scripting_core::field_map::{
        dynamic_binary_to_toml, dynamic_toml_to_binary, DynamicFieldEntry, DynamicFieldKind,
        DYNAMIC_TAG_STRING, FIELD_TAG_NODE_REF,
    };

    use super::{descriptor_value_to_toml, script_descriptor_value_to_toml, toml_null_marker};

    #[test]
    fn descriptor_collection_defaults_hydrate_through_native_storage() {
        let descriptor_dictionary = serde_json::json!([
            { "Key": "nullable", "Value": null },
            { "Key": "stable", "Value": "one" },
            { "Key": "stable", "Value": "two" }
        ]);
        let generic_dictionary = descriptor_value_to_toml(&descriptor_dictionary).unwrap();
        assert!(!generic_dictionary.as_array().unwrap()[0]
            .as_table()
            .unwrap()
            .contains_key("Value"));
        let collection_type = FieldType::Array {
            element: Box::new(FieldType::String),
        };
        let authored_dictionary =
            script_descriptor_value_to_toml(&descriptor_dictionary, &collection_type).unwrap();
        let rows = authored_dictionary.as_array().unwrap();
        assert_eq!(
            rows[0].as_table().and_then(|row| row.get("Value")),
            Some(&toml_null_marker())
        );

        let dictionary_field = DynamicFieldEntry {
            replication: Default::default(),
            kind: DynamicFieldKind::Dictionary,
            element_tag: 0,
            key_tag: DYNAMIC_TAG_STRING,
            value_tag: DYNAMIC_TAG_STRING,
            name: "Lookup".to_owned(),
            aliases: vec![],
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        };
        let dictionary_bytes =
            dynamic_toml_to_binary(&authored_dictionary, &dictionary_field).unwrap();
        assert_eq!(
            i32::from_le_bytes(dictionary_bytes[..4].try_into().unwrap()),
            2
        );
        let restored_dictionary =
            dynamic_binary_to_toml(&dictionary_bytes, &dictionary_field).unwrap();
        let restored_rows = restored_dictionary.as_array().unwrap();
        assert_eq!(restored_rows.len(), 2);
        assert_eq!(
            restored_rows[0]
                .as_table()
                .and_then(|row| row.get("Key"))
                .and_then(toml::Value::as_str),
            Some("nullable")
        );
        assert_eq!(
            restored_rows[0].as_table().and_then(|row| row.get("Value")),
            Some(&toml_null_marker())
        );
        assert_eq!(
            restored_rows[1]
                .as_table()
                .and_then(|row| row.get("Value"))
                .and_then(toml::Value::as_str),
            Some("two")
        );

        let descriptor_references =
            serde_json::json!([null, "12345678-1234-5678-9abc-def012345678"]);
        let authored_references =
            script_descriptor_value_to_toml(&descriptor_references, &collection_type).unwrap();
        assert_eq!(
            authored_references.as_array().unwrap()[0],
            toml_null_marker()
        );
        let reference_set_field = DynamicFieldEntry {
            replication: Default::default(),
            kind: DynamicFieldKind::Set,
            element_tag: FIELD_TAG_NODE_REF,
            key_tag: 0,
            value_tag: 0,
            name: "Targets".to_owned(),
            aliases: vec![],
            element_layout: Vec::new(),
            key_layout: Vec::new(),
            value_layout: Vec::new(),
        };
        let reference_bytes =
            dynamic_toml_to_binary(&authored_references, &reference_set_field).unwrap();
        assert_eq!(&reference_bytes[4..20], &[0; 16]);
        let restored_references =
            dynamic_binary_to_toml(&reference_bytes, &reference_set_field).unwrap();
        assert_eq!(
            restored_references.as_array().unwrap()[0].as_str(),
            Some("")
        );
    }
}
