use acacia_api_desc::{DescriptorValue, FieldType};

pub(super) fn format_component_field(
    ty: &FieldType,
    stored: Option<&toml::Value>,
    default: Option<&DescriptorValue>,
) -> String {
    if let Some(value) = stored {
        format_component_toml(ty, value)
    } else if let Some(default) = default {
        format_component_json(ty, &default.0)
    } else {
        String::new()
    }
}

pub fn format_component_toml(ty: &FieldType, value: &toml::Value) -> String {
    match ty {
        FieldType::Vec2
        | FieldType::Vec3
        | FieldType::Vec4
        | FieldType::Quat
        | FieldType::Color => match value.as_array() {
            Some(items) => items
                .iter()
                .map(scalar_toml_string)
                .collect::<Vec<_>>()
                .join(", "),
            None => scalar_toml_string(value),
        },
        _ => scalar_toml_string(value),
    }
}

pub(super) fn scalar_toml_string(value: &toml::Value) -> String {
    match value {
        toml::Value::String(text) => text.clone(),
        toml::Value::Integer(number) => number.to_string(),
        toml::Value::Float(number) => number.to_string(),
        toml::Value::Boolean(flag) => flag.to_string(),
        other => other.to_string(),
    }
}

fn format_component_json(ty: &FieldType, value: &serde_json::Value) -> String {
    match ty {
        FieldType::Vec2
        | FieldType::Vec3
        | FieldType::Vec4
        | FieldType::Quat
        | FieldType::Color => match value.as_array() {
            Some(items) => items
                .iter()
                .map(scalar_json_string)
                .collect::<Vec<_>>()
                .join(", "),
            None => scalar_json_string(value),
        },
        _ => scalar_json_string(value),
    }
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
