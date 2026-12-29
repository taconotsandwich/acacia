//! Variable-size ("dynamic") field wire format: scalars and collections
//! serialized to/from TOML. A leading `-1` length encodes a null
//! collection/string; null is surfaced to TOML through an explicit marker table
//! so `Option<T>` fields round-trip distinctly from an empty collection.

pub(super) mod aggregate;
pub(super) mod conversion;
pub(super) mod scalar;
pub(super) mod validation;

pub(crate) const NULL_MARKER_KEY: &str = "__acacia_null";
pub(crate) const DICTIONARY_KEY_FIELD: &str = "Key";
pub(crate) const DICTIONARY_VALUE_FIELD: &str = "Value";

pub(crate) fn null_value() -> acacia_binary::Value {
    let mut table = acacia_binary::Table::new();
    table.insert(NULL_MARKER_KEY.to_owned(), acacia_binary::Value::Boolean(true));
    acacia_binary::Value::Table(table)
}

pub(crate) fn is_null_value(value: &acacia_binary::Value) -> bool {
    value.as_table().is_some_and(|table| {
        table.len() == 1 && table.get(NULL_MARKER_KEY).and_then(acacia_binary::Value::as_bool) == Some(true)
    })
}

pub(crate) fn dictionary_row(key: acacia_binary::Value, value: acacia_binary::Value) -> acacia_binary::Value {
    let mut row = acacia_binary::Table::new();
    row.insert(DICTIONARY_KEY_FIELD.to_owned(), key);
    row.insert(DICTIONARY_VALUE_FIELD.to_owned(), value);
    acacia_binary::Value::Table(row)
}

pub(super) fn dictionary_row_values(
    row: &acacia_binary::Value,
) -> Option<(&acacia_binary::Value, &acacia_binary::Value)> {
    let row = row.as_table()?;
    if row.len() != 2 {
        return None;
    }
    Some((row.get(DICTIONARY_KEY_FIELD)?, row.get(DICTIONARY_VALUE_FIELD)?))
}
