/// Convert a parsed [`acacia_binary::Value`] into a `toml_edit` item for in-place writes.
/// Project asset field editors only produce scalars and simple arrays here.
pub(super) fn toml_value_to_item(value: &acacia_binary::Value) -> toml_edit::Item {
    match value {
        acacia_binary::Value::String(text) => toml_edit::value(text.clone()),
        acacia_binary::Value::Integer(number) => toml_edit::value(*number),
        acacia_binary::Value::Float(number) => toml_edit::value(*number),
        acacia_binary::Value::Boolean(flag) => toml_edit::value(*flag),
        acacia_binary::Value::Array(items) => {
            let mut array = toml_edit::Array::new();
            for item in items {
                match item {
                    acacia_binary::Value::Float(number) => array.push(*number),
                    acacia_binary::Value::Integer(number) => array.push(*number),
                    acacia_binary::Value::Boolean(flag) => array.push(*flag),
                    acacia_binary::Value::String(text) => array.push(text.clone()),
                    _ => {}
                }
            }
            toml_edit::value(array)
        }
        other => toml_edit::value(other.to_string()),
    }
}
