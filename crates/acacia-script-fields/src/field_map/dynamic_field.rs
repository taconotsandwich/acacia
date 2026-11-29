//! Variable-size ("dynamic") field wire format: scalars and collections
//! serialized to/from TOML. A leading `-1` length encodes a null
//! collection/string; null is surfaced to TOML through an explicit marker table
//! so `Option<T>` fields round-trip distinctly from an empty collection.

use std::io::Cursor;

use super::cursor::{
    read_exact, read_f32, read_f64, read_i8, read_i16, read_i32, read_i64, read_u8, read_u16,
    read_u32, read_u64, write_i32,
};
use super::hash_collection::{HashCollectionSpec, build_hash_collection_index};
use super::types::{
    AggregateLeaf, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_BOOL, DYNAMIC_TAG_CHAR, DYNAMIC_TAG_F32,
    DYNAMIC_TAG_F64, DYNAMIC_TAG_I8, DYNAMIC_TAG_I16, DYNAMIC_TAG_I32, DYNAMIC_TAG_I64,
    DYNAMIC_TAG_QUATERNION, DYNAMIC_TAG_STRING, DYNAMIC_TAG_U8, DYNAMIC_TAG_U16, DYNAMIC_TAG_U32,
    DYNAMIC_TAG_U64, DYNAMIC_TAG_VECTOR2, DYNAMIC_TAG_VECTOR3, DYNAMIC_TAG_VECTOR4,
    DynamicFieldEntry, DynamicFieldKind, FIELD_TAG_ASSET_REF, FIELD_TAG_NODE_REF,
    FIELD_TAG_REFERENCE_RID, MAX_REFERENCE_RID, u64_to_value, value_to_u64,
};

pub(crate) const NULL_MARKER_KEY: &str = "__acacia_null";
pub(crate) const DICTIONARY_KEY_FIELD: &str = "Key";
pub(crate) const DICTIONARY_VALUE_FIELD: &str = "Value";

pub(crate) fn null_value() -> acacia_binary::Value {
    let mut table = acacia_binary::Table::new();
    table.insert(
        NULL_MARKER_KEY.to_owned(),
        acacia_binary::Value::Boolean(true),
    );
    acacia_binary::Value::Table(table)
}

pub(crate) fn is_null_value(value: &acacia_binary::Value) -> bool {
    value.as_table().is_some_and(|table| {
        table.len() == 1
            && table
                .get(NULL_MARKER_KEY)
                .and_then(acacia_binary::Value::as_bool)
                == Some(true)
    })
}

pub(crate) fn dictionary_row(
    key: acacia_binary::Value,
    value: acacia_binary::Value,
) -> acacia_binary::Value {
    let mut row = acacia_binary::Table::new();
    row.insert(DICTIONARY_KEY_FIELD.to_owned(), key);
    row.insert(DICTIONARY_VALUE_FIELD.to_owned(), value);
    acacia_binary::Value::Table(row)
}

fn dictionary_row_values(
    row: &acacia_binary::Value,
) -> Option<(&acacia_binary::Value, &acacia_binary::Value)> {
    let row = row.as_table()?;
    if row.len() != 2 {
        return None;
    }
    Some((
        row.get(DICTIONARY_KEY_FIELD)?,
        row.get(DICTIONARY_VALUE_FIELD)?,
    ))
}

include!("dynamic_field/conversion.rs");
include!("dynamic_field/validation.rs");
include!("dynamic_field/aggregate.rs");
include!("dynamic_field/scalar.rs");
