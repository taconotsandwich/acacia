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
mod tests {
    use super::{
        LoadMode, Table, TreeCodec, TreeError, TreeObject, TreeReader, TreeWriter, Value,
        read_table_into, version, write_table,
    };
    use alloc::boxed::Box;
    use alloc::string::String;

    /// A test-only leaf: an integer.
    #[derive(Debug, Default, PartialEq)]
    struct Count(i64);

    impl TreeCodec for Count {
        fn write(&mut self, _: &mut TreeWriter) -> Result<Value, TreeError> {
            Ok(Value::Integer(self.0))
        }

        fn read_into<'a>(&mut self, r: &mut TreeReader<'a>, v: &'a Value) -> Result<(), TreeError> {
            *self = Self::read_new(r, v)?;
            Ok(())
        }

        fn read_new<'a>(_: &mut TreeReader<'a>, v: &'a Value) -> Result<Self, TreeError> {
            match v {
                Value::Integer(number) => Ok(Self(*number)),
                _ => Err(TreeError::new("Expected an integer.")),
            }
        }
    }

    #[derive(Debug, Default, PartialEq)]
    struct Pair {
        first: Count,
        second: Count,
        child: Option<Box<Pair>>,
    }

    crate::object_codec!(Pair);

    impl TreeObject for Pair {
        const NAME: &'static str = "Tests.Pair";
        const VERSION: i32 = 2;

        fn write_fields(&mut self, w: &mut TreeWriter) -> Result<Table, TreeError> {
            let mut table = Table::new();
            version(&mut table, Self::VERSION);
            w.enter()?;
            if let Some(child) = &mut self.child {
                w.field(&mut table, "child", child.as_mut())?;
            }
            w.field(&mut table, "first", &mut self.first)?;
            w.field(&mut table, "second", &mut self.second)?;
            w.exit();
            Ok(table)
        }

        fn read_fields<'a>(
            &mut self,
            r: &mut TreeReader<'a>,
            table: &'a Table,
            reserved: usize,
        ) -> Result<(), TreeError> {
            let Some(_) = r.version(table, Self::VERSION)? else {
                return Ok(());
            };
            let mut found = reserved;
            if let Some(stored) = super::lookup(table, "child", &[]) {
                found += 1;
                let mut child = Pair::default();
                match child.read_into(r, stored) {
                    Ok(()) => self.child = Some(Box::new(child)),
                    Err(error) => r.field_error(error, "child")?,
                }
            }
            r.field(table, &mut found, "first", &["one"], &mut self.first)?;
            r.field(table, &mut found, "second", &[], &mut self.second)?;
            r.end_table(
                table,
                found,
                &["child", "first", "one", "second"],
                reserved != 0,
            )
        }
    }

    fn entries(pairs: &[(&str, Value)]) -> Table {
        pairs
            .iter()
            .map(|(key, value)| (String::from(*key), value.clone()))
            .collect()
    }

    #[test]
    fn writes_sorted_fields_and_the_version() {
        let mut pair = Pair {
            first: Count(1),
            second: Count(2),
            child: None,
        };
        let table = write_table(&mut pair).expect("writes");
        assert_eq!(
            table,
            entries(&[
                ("$version", Value::Integer(2)),
                ("first", Value::Integer(1)),
                ("second", Value::Integer(2)),
            ])
        );
    }

    #[test]
    fn a_missing_key_keeps_the_field_and_a_former_name_reads() {
        let mut pair = Pair {
            first: Count(5),
            second: Count(6),
            child: None,
        };
        read_table_into(
            &entries(&[("one", Value::Integer(9))]),
            &mut pair,
            LoadMode::Strict,
        )
        .expect("reads");
        assert_eq!(pair.first, Count(9));
        assert_eq!(pair.second, Count(6));
    }

    #[test]
    fn strict_reads_fail_with_the_path_and_lenient_reads_keep_the_field() {
        let stored = entries(&[(
            "child",
            Value::Table(entries(&[("second", Value::Boolean(true))])),
        )]);
        let mut pair = Pair::default();
        let error = read_table_into(&stored, &mut pair, LoadMode::Strict).expect_err("strict");
        assert_eq!(error.to_string(), "child.second: Expected an integer.");

        let mut lenient = Pair {
            first: Count(3),
            ..Pair::default()
        };
        read_table_into(&stored, &mut lenient, LoadMode::Lenient).expect("lenient");
        assert_eq!(lenient.child.as_deref(), Some(&Pair::default()));
        assert_eq!(lenient.first, Count(3));
    }

    #[test]
    fn object_nesting_stops_at_sixty_four_levels() {
        let mut pair = Pair::default();
        for _ in 0..64 {
            pair = Pair {
                child: Some(Box::new(pair)),
                ..Pair::default()
            };
        }
        let error = write_table(&mut pair).expect_err("too deep");
        assert!(error.path().starts_with("child.child."));
        assert_eq!(
            error.detail(),
            "objects nest deeper than 64 levels; a by-value class may refer back to itself."
        );
    }

    #[test]
    fn a_field_list_writes_a_root_tree_and_reads_against_its_known_keys() {
        let mut first = Count(4);
        let bytes = super::write_fields_with(|w, table| w.field(table, "first", &mut first))
            .expect("writes");
        assert_eq!(
            acacia_binary::binary_value::decode_table(&bytes).expect("decodes"),
            entries(&[("first", Value::Integer(4))])
        );

        let mut read = Count(0);
        super::read_fields_with(&bytes, LoadMode::Strict, &["first"], |r, table, found| {
            r.field(table, found, "first", &[], &mut read)
        })
        .expect("reads");
        assert_eq!(read, Count(4));

        let error = super::read_fields_with(&bytes, LoadMode::Strict, &[], |_, _, _| Ok(()))
            .expect_err("unknown key");
        assert_eq!(error.to_string(), "first: unknown key.");
        super::read_fields_with(&bytes, LoadMode::Lenient, &[], |_, _, _| Ok(()))
            .expect("lenient reads drop the key");
    }

    #[test]
    fn type_ids_hash_the_canonical_name() {
        assert_eq!(
            Pair::TYPE_ID,
            xxhash_rust::const_xxh64::xxh64(b"Tests.Pair", 0)
        );
    }
}
