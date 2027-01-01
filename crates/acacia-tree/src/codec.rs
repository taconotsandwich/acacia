//! The traits a type implements to live in a value tree.
//!
//! [`TreeCodec`] is the per-value contract every field type has: write a value, read one
//! into an existing value (so a missing key keeps what is there), or read a fresh one.
//! [`TreeObject`] is the table-shaped type the `#[serializable]` derive generates: named
//! fields in UTF-8 key order, a version, former names. [`TreeKey`] spells a dictionary key.

use crate::error::TreeError;
use crate::reader::{TreeReader, table_of};
use crate::writer::TreeWriter;
use acacia_binary::{Table, Value};
use alloc::string::String;

/// One value in a tree.
#[diagnostic::on_unimplemented(
    message = "ACASER001: `{Self}` cannot be stored in a value tree",
    label = "the type has no tree encoding",
    note = "mark the type `#[serializable]`, or mark the field `#[via_serde]` to store a type that implements serde's `Serialize` and `DeserializeOwned`"
)]
pub trait TreeCodec: Sized {
    /// The tree for this value. Takes `&mut self` because an object's before-save hook may
    /// change it first.
    fn write(&mut self, writer: &mut TreeWriter) -> Result<Value, TreeError>;

    /// Reads `value` into `self`: an object keeps the fields `value` does not name; a leaf
    /// or a collection is replaced whole.
    fn read_into(&mut self, reader: &mut TreeReader, value: &Value) -> Result<(), TreeError>;

    /// A new value read from `value`: an object starts from its default.
    fn read_new(reader: &mut TreeReader, value: &Value) -> Result<Self, TreeError>;
}

/// A type stored as a table of named fields, the shape `#[serializable]` generates.
pub trait TreeObject: TreeCodec + Default {
    /// The canonical name, the source of the type id.
    const NAME: &'static str;
    /// The last segment of [`TreeObject::NAME`].
    const SIMPLE_NAME: &'static str = simple_name(Self::NAME);
    /// Old canonical names of the type, newest first.
    const FORMER_NAMES: &'static [&'static str] = &[];
    /// The stored-data version; a tree with a smaller `$version` is upgraded on read.
    const VERSION: i32 = crate::DEFAULT_TREE_VERSION;
    /// The id persistence keys this type by: XXH64 of [`TreeObject::NAME`], seed 0, the id
    /// the managed side derives from the same name.
    const TYPE_ID: u64 = type_id(Self::NAME);
    /// The keys the fields are stored under, in UTF-8 order.
    const KEYS: &'static [&'static str] = &[];
    /// The stored fields as `(key, type_name)` pairs in UTF-8 key order.
    const FIELDS: &'static [(&'static str, &'static str)] = &[];

    /// The fields as a table, in UTF-8 key order.
    fn write_fields(&mut self, writer: &mut TreeWriter) -> Result<Table, TreeError>;

    /// Reads the fields `table` holds into `self`.
    fn read_fields(&mut self, reader: &mut TreeReader, table: &Table) -> Result<(), TreeError>;
}

/// A dictionary key: text as is, an integer in canonical decimal, an enum by name.
#[diagnostic::on_unimplemented(
    message = "ACASER001: `{Self}` cannot be a dictionary key in a value tree",
    label = "not a dictionary key",
    note = "a dictionary key is a string, an enum or an integer"
)]
pub trait TreeKey: Sized {
    fn encode_key(&self) -> Result<String, TreeError>;
    fn decode_key(key: &str) -> Result<Self, TreeError>;
}

/// The last `.`-separated segment of a canonical name: `"Game.Weapon"` gives `"Weapon"`.
pub const fn simple_name(name: &str) -> &str {
    last_segment(name, b'.')
}

/// The part of `name` after its last `separator`, an ASCII byte.
pub(crate) const fn last_segment(name: &str, separator: u8) -> &str {
    let bytes = name.as_bytes();
    let mut start = bytes.len();
    while start > 0 && bytes[start - 1] != separator {
        start -= 1;
    }
    match core::str::from_utf8(bytes.split_at(start).1) {
        Ok(segment) => segment,
        Err(_) => name,
    }
}

/// The id persistence keys a type by: XXH64 of its canonical name, seed 0.
pub const fn type_id(name: &str) -> u64 {
    xxhash_rust::const_xxh64::xxh64(name.as_bytes(), 0)
}

/// [`TreeCodec::write`] of an object.
pub fn write_object<T: TreeObject>(value: &mut T, writer: &mut TreeWriter) -> Result<Value, TreeError> {
    value.write_fields(writer).map(Value::Table)
}

/// [`TreeCodec::read_into`] of an object: a table, read field by field into `value`.
pub fn read_object<T: TreeObject>(value: &mut T, reader: &mut TreeReader, tree: &Value) -> Result<(), TreeError> {
    let table = table_of(tree)?;
    value.read_fields(reader, table)
}

/// [`TreeCodec::read_new`] of an object: its default with the stored fields read in.
pub fn read_new_object<T: TreeObject>(reader: &mut TreeReader, tree: &Value) -> Result<T, TreeError> {
    let mut value = T::default();
    read_object(&mut value, reader, tree)?;
    Ok(value)
}

/// Implements [`TreeCodec`] for a [`TreeObject`] through the object helpers.
#[macro_export]
macro_rules! object_codec {
    ($type:ty) => {
        impl $crate::TreeCodec for $type {
            fn write(
                &mut self,
                writer: &mut $crate::TreeWriter,
            ) -> ::core::result::Result<$crate::Value, $crate::TreeError> {
                $crate::write_object(self, writer)
            }

            fn read_into(
                &mut self,
                reader: &mut $crate::TreeReader,
                value: &$crate::Value,
            ) -> ::core::result::Result<(), $crate::TreeError> {
                $crate::read_object(self, reader, value)
            }

            fn read_new(
                reader: &mut $crate::TreeReader,
                value: &$crate::Value,
            ) -> ::core::result::Result<Self, $crate::TreeError> {
                $crate::read_new_object(reader, value)
            }
        }
    };
}
