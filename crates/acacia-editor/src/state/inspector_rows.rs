use acacia_node::COMPONENT_METADATA_TABLE;

use super::field_display::scalar_value_string;
use super::field_values::is_numeric_array;
use super::{FieldHints, InspectorField};

pub(super) fn raw_component_rows(
    component_name: &str,
    value: &acacia_binary::Value,
) -> Vec<InspectorField> {
    fn raw_component_field(component_name: &str, name: &str, value: String) -> InspectorField {
        let mut field = InspectorField::new(component_name, name, value);
        field.component = component_name.to_string();
        field
    }

    // A non-table value should not occur, but it stays visible as one
    // read-only row rather than being dropped.
    let Some(table) = value.as_table() else {
        return vec![raw_component_field(
            component_name,
            component_name,
            scalar_value_string(value),
        )];
    };
    table
        .iter()
        .filter(|(key, _)| key.as_str() != COMPONENT_METADATA_TABLE)
        .map(|(key, entry)| {
            raw_component_field(component_name, key.as_str(), scalar_value_string(entry))
        })
        .collect()
}

/// The non-editable header row that opens a script's inspector section. The
/// section header chrome keys off this `is_script` row; `value` is the script
/// key for a normal attach, or a scalar dump for the defensive non-table case.
pub(super) fn script_header_row(script_name: &str, value: String) -> InspectorField {
    InspectorField {
        group: script_name.to_string(),
        name: "Script".to_string(),
        value,
        raw_value: String::new(),
        editable: false,
        field_key: String::new(),
        component: script_name.to_string(),
        editor_kind: "none".to_string(),
        enum_variants: Vec::new(),
        option_values: Vec::new(),
        is_script: true,
        is_overridden: false,
        revert_value: None,
        array_index: -1,
        fixed_size: false,
        asset_type: None,
        hints: FieldHints::default(),
    }
}

pub(super) fn script_notice_row(script_name: &str, message: &str) -> InspectorField {
    InspectorField {
        group: script_name.to_string(),
        name: message.to_string(),
        value: String::new(),
        raw_value: String::new(),
        editable: false,
        field_key: String::new(),
        component: script_name.to_string(),
        editor_kind: "none".to_string(),
        enum_variants: Vec::new(),
        option_values: Vec::new(),
        is_script: true,
        is_overridden: false,
        revert_value: None,
        array_index: -1,
        fixed_size: false,
        asset_type: None,
        hints: FieldHints::default(),
    }
}

/// Fallback rows for a script with no manifest entry: render whatever the table
/// already holds, with the editor kind inferred from each value's base TOML type.
pub(super) fn raw_script_field_rows(
    script_name: &str,
    table: &acacia_binary::Table,
) -> Vec<InspectorField> {
    table
        .iter()
        .filter(|(field_name, _)| field_name.as_str() != COMPONENT_METADATA_TABLE)
        .map(|(field_name, field_value)| {
            let (editor_kind, editable) = editor_kind_for_script_value(field_value);
            InspectorField {
                group: script_name.to_string(),
                name: field_name.clone(),
                value: format_script_field(field_value),
                raw_value: String::new(),
                editable,
                field_key: field_name.clone(),
                component: script_name.to_string(),
                editor_kind: editor_kind.to_string(),
                enum_variants: Vec::new(),
                option_values: Vec::new(),
                is_script: true,
                is_overridden: false,
                revert_value: None,
                array_index: -1,
                fixed_size: false,
                asset_type: None,
                hints: FieldHints::default(),
            }
        })
        .collect()
}

pub(super) fn editor_kind_for_script_value(value: &acacia_binary::Value) -> (&'static str, bool) {
    match value {
        acacia_binary::Value::Boolean(_) => ("bool", true),
        acacia_binary::Value::Integer(_) | acacia_binary::Value::Float(_) => ("text", true),
        acacia_binary::Value::String(_) => ("text", true),
        acacia_binary::Value::Array(items) if is_numeric_array(items) && items.len() == 2 => {
            ("vec2", true)
        }
        acacia_binary::Value::Array(items) if is_numeric_array(items) && items.len() == 3 => {
            ("vec3", true)
        }
        acacia_binary::Value::Array(items) if is_numeric_array(items) && items.len() == 4 => {
            ("vec4", true)
        }
        acacia_binary::Value::Array(items) if is_numeric_array(items) => ("text", true),
        acacia_binary::Value::Array(_)
        | acacia_binary::Value::Table(_)
        | acacia_binary::Value::Datetime(_) => ("none", false),
    }
}

fn format_script_field(value: &acacia_binary::Value) -> String {
    match value {
        acacia_binary::Value::Array(items) => items
            .iter()
            .map(scalar_value_string)
            .collect::<Vec<_>>()
            .join(", "),
        acacia_binary::Value::Table(table) => format!("{{{} fields}}", table.len()),
        other => scalar_value_string(other),
    }
}
