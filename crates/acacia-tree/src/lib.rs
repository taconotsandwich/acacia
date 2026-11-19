#![forbid(unsafe_code)]
#![cfg_attr(not(feature = "std"), no_std)]

//! Value-tree serialization with the rules of the managed `TreeSerializer`: the same `AVAL`
//! bytes, field order, reserved keys, former names, versions, Strict and Lenient reads and
//! error paths, so one logical type reads and writes the same file from Rust and C#.

extern crate alloc;

mod codec;
mod collections;
mod contract;
mod enums;
mod error;
mod leaves;
mod math;
mod probe;
mod reader;
// Reference reads build `Shared` values, which need `std`.
#[cfg_attr(not(feature = "std"), allow(dead_code))]
mod references;
#[cfg(feature = "std")]
mod shared;
pub mod text;
mod upgrade;
mod values;
pub mod via_serde;
mod writer;

use acacia_binary::binary_value::{decode_table, encode_table};
use alloc::string::ToString;
use alloc::vec::Vec;

pub use acacia_binary::{Table, Value};
pub use codec::{
    TreeCodec, TreeKey, TreeObject, read_new_object, read_object, simple_name, type_id,
    write_object,
};
pub use collections::TreeSetElement;
pub use enums::{TreeEnum, decode_enum_key, encode_enum_key, read_enum, write_enum};
pub use error::TreeError;
pub use math::{Color, Color32, RangeInt, Rect, RectInt};
pub use reader::{
    DATA_TYPE_KEY, LoadMode, TreeReader, array_of, duplicate, integer_key, lookup, narrow_key,
    string_key, table_of, uint64_key,
};
pub use references::{Implementation, TreeReference};
#[cfg(feature = "std")]
pub use shared::Shared;
pub use upgrade::{SerializationCallbacks, StoredFields, Upgradable};
pub use writer::{
    ID_KEY, MAX_DEPTH, NULL_KEY, REF_KEY, TYPE_KEY, TreeWriter, VERSION_KEY, identify,
    index_segment, is_null, key_of, key_segment, null, reference, sort_set, sort_set_by, version,
};

#[doc(hidden)]
pub mod __private {
    pub use crate::contract::{former_name_in_use, same_name, stores_key};
    pub use crate::probe::{CallbacksFallback, CallbacksSlot, Probe, UpgradeFallback, UpgradeSlot};
    pub use alloc::string::String;
    pub use core::marker::PhantomData;
}

/// The `AVAL` bytes of `value`.
pub fn write<T: TreeObject>(value: &mut T) -> Result<Vec<u8>, TreeError> {
    let table = write_table(value)?;
    encode_table(&table).map_err(|error| TreeError::new(error.to_string()))
}

/// The tree of `value`, which nests at most [`MAX_DEPTH`] levels.
pub fn write_table<T: TreeObject>(value: &mut T) -> Result<Table, TreeError> {
    let table = value.write_fields(&mut TreeWriter::new())?;
    for item in table.values() {
        require_depth(item, 1)?;
    }
    Ok(table)
}

/// A new value read from `bytes`, starting from its default.
pub fn read<T: TreeObject>(bytes: &[u8], mode: LoadMode) -> Result<T, TreeError> {
    let mut value = T::default();
    read_into(bytes, &mut value, mode)?;
    Ok(value)
}

/// Reads `bytes` into `target`: a field the tree does not name keeps its value.
pub fn read_into<T: TreeObject>(
    bytes: &[u8],
    target: &mut T,
    mode: LoadMode,
) -> Result<(), TreeError> {
    let table = decode_table(bytes).map_err(|error| TreeError::new(error.to_string()))?;
    read_table_into(&table, target, mode)
}

/// Reads a decoded tree into `target`.
pub fn read_table_into<T: TreeObject>(
    table: &Table,
    target: &mut T,
    mode: LoadMode,
) -> Result<(), TreeError> {
    let mut reader = TreeReader::new(mode, table, false);
    target.read_fields(&mut reader, table, 0)
}

/// A new data asset read from its tree, starting from its default. A data asset reads
/// Strict, holds a tree that shares no object, and names a reference implementation with
/// `type`; `table` is the asset's fields, without the root `type` that names the asset.
pub fn read_data_asset<T: TreeObject>(table: &Table) -> Result<T, TreeError> {
    let mut value = T::default();
    read_data_asset_into(table, &mut value)?;
    Ok(value)
}

/// Reads a data asset's tree into `target`, as [`read_data_asset`] does.
pub fn read_data_asset_into<T: TreeObject>(table: &Table, target: &mut T) -> Result<(), TreeError> {
    let mut reader = TreeReader::new(LoadMode::Strict, table, true);
    target.read_fields(&mut reader, table, 0)
}

/// The `AVAL` bytes of a root tree whose fields `write` adds: for an owner that picks the
/// fields it stores instead of being a [`TreeObject`], such as an editor window.
pub fn write_fields_with(
    write: impl FnOnce(&mut TreeWriter, &mut Table) -> Result<(), TreeError>,
) -> Result<Vec<u8>, TreeError> {
    let mut writer = TreeWriter::new();
    let mut table = Table::new();
    writer.enter()?;
    write(&mut writer, &mut table)?;
    writer.exit();
    for item in table.values() {
        require_depth(item, 1)?;
    }
    encode_table(&table).map_err(|error| TreeError::new(error.to_string()))
}

/// Reads `bytes` as a root tree with `read`, which reads the fields it knows and counts
/// each key it finds. A Strict read then fails on the first key outside `known`, the
/// fields' names and former names.
pub fn read_fields_with(
    bytes: &[u8],
    mode: LoadMode,
    known: &[&str],
    read: impl for<'a> FnOnce(&mut TreeReader<'a>, &'a Table, &mut usize) -> Result<(), TreeError>,
) -> Result<(), TreeError> {
    let table = decode_table(bytes).map_err(|error| TreeError::new(error.to_string()))?;
    let mut reader = TreeReader::new(mode, &table, false);
    let mut found = 0;
    read(&mut reader, &table, &mut found)?;
    reader.end_table(&table, found, known, false)
}

fn require_depth(value: &Value, depth: usize) -> Result<(), TreeError> {
    if depth > MAX_DEPTH {
        return Err(TreeError::new(alloc::format!(
            "the value nests deeper than {MAX_DEPTH} levels."
        )));
    }
    match value {
        Value::Table(table) => table
            .values()
            .try_for_each(|item| require_depth(item, depth + 1)),
        Value::Array(items) => items
            .iter()
            .try_for_each(|item| require_depth(item, depth + 1)),
        _ => Ok(()),
    }
}

#[cfg(test)]
#[path = "tests/lib.rs"]
mod tests;
