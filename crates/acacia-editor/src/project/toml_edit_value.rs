/// Convert a parsed [`toml::Value`] into a `toml_edit` item for in-place writes.
/// Project asset field editors only produce scalars and simple arrays here.
pub(super) fn toml_value_to_item(value: &toml::Value) -> toml_edit::Item {
    match value {
        toml::Value::String(text) => toml_edit::value(text.clone()),
        toml::Value::Integer(number) => toml_edit::value(*number),
        toml::Value::Float(number) => toml_edit::value(*number),
        toml::Value::Boolean(flag) => toml_edit::value(*flag),
        toml::Value::Array(items) => {
            let mut array = toml_edit::Array::new();
            for item in items {
                match item {
                    toml::Value::Float(number) => array.push(*number),
                    toml::Value::Integer(number) => array.push(*number),
                    toml::Value::Boolean(flag) => array.push(*flag),
                    toml::Value::String(text) => array.push(text.clone()),
                    _ => {}
                }
            }
            toml_edit::value(array)
        }
        other => toml_edit::value(other.to_string()),
    }
}
