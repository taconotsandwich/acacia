//! Arrays, sets and dictionaries with the managed rules. A `Vec` is an array in its own
//! order. A set is an array in a canonical order: text, integers and enums sorted (null
//! first, integers by value, text by UTF-8 bytes), shared references in the order
//! [`TreeWriter::order_reference_set`] gives. A dictionary is a table of encoded keys whose
//! values are written in the UTF-8 order of those keys, so every `$ref` follows its `$id`.
//!
//! A read builds a new collection. An element that fails, or that repeats an earlier one,
//! fails the whole collection, with its index or stored key in the path of a Strict read.

use crate::codec::{TreeCodec, TreeKey};
use crate::error::TreeError;
use crate::reader::{TreeReader, array_of, duplicate, table_of};
use crate::writer::{TreeWriter, index_segment, key_segment, sort_set};
use acacia_binary::{Table, Value};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;

/// A type a set holds: text, an integer, an enum or a shared reference, as a managed set
/// holds. Writing a set clones its elements, which a set cannot hand out mutably.
#[diagnostic::on_unimplemented(
    message = "ACASER001: `{Self}` cannot be a set element in a value tree",
    label = "not a set element",
    note = "a set holds strings, enums or integers"
)]
pub trait TreeSetElement: TreeCodec + Clone {}

macro_rules! set_elements {
    ($($type:ty),* $(,)?) => {
        $(impl TreeSetElement for $type {})*
    };
}

set_elements!(String, Option<String>, i8, u8, i16, u16, i32, u32, i64, u64);

impl<T: TreeCodec> TreeCodec for Vec<T> {
    fn write(&mut self, writer: &mut TreeWriter) -> Result<Value, TreeError> {
        let mut items = Vec::with_capacity(self.len());
        for (index, item) in self.iter_mut().enumerate() {
            let tree = item
                .write(writer)
                .map_err(|error| error.at(&index_segment(index), false))?;
            items.push(tree);
        }
        Ok(Value::Array(items))
    }

    fn read_into<'a>(
        &mut self,
        reader: &mut TreeReader<'a>,
        value: &'a Value,
    ) -> Result<(), TreeError> {
        *self = Self::read_new(reader, value)?;
        Ok(())
    }

    fn read_new<'a>(reader: &mut TreeReader<'a>, value: &'a Value) -> Result<Self, TreeError> {
        let items = array_of(value)?;
        let mut result = Vec::with_capacity(items.len());
        for (index, item) in items.iter().enumerate() {
            let element = T::read_new(reader, item)
                .map_err(|error| reader.element_error(error, &index_segment(index)))?;
            result.push(element);
        }
        Ok(result)
    }
}

/// The array of a set's elements, in the canonical order.
fn write_set<'s, T: TreeSetElement + 's>(
    elements: impl Iterator<Item = &'s T>,
    writer: &mut TreeWriter,
) -> Result<Value, TreeError> {
    let mut elements: Vec<T> = elements.cloned().collect();
    if T::IS_REFERENCE {
        elements = writer.order_reference_set(elements)?;
    }
    let mut items = Vec::with_capacity(elements.len());
    for (index, element) in elements.iter_mut().enumerate() {
        let tree = element
            .write(writer)
            .map_err(|error| error.at(&index_segment(index), false))?;
        items.push(tree);
    }
    if !T::IS_REFERENCE {
        sort_set(&mut items);
    }
    Ok(Value::Array(items))
}

/// Reads each element of a stored set through `insert`, which is false for a repeat.
fn read_set<'a, T: TreeSetElement>(
    reader: &mut TreeReader<'a>,
    value: &'a Value,
    mut insert: impl FnMut(T) -> bool,
) -> Result<(), TreeError> {
    for (index, item) in array_of(value)?.iter().enumerate() {
        T::read_new(reader, item)
            .and_then(|element| {
                if insert(element) {
                    Ok(())
                } else {
                    Err(duplicate("the element"))
                }
            })
            .map_err(|error| reader.element_error(error, &index_segment(index)))?;
    }
    Ok(())
}

impl<T: TreeSetElement + Ord> TreeCodec for BTreeSet<T> {
    fn write(&mut self, writer: &mut TreeWriter) -> Result<Value, TreeError> {
        write_set(self.iter(), writer)
    }

    fn read_into<'a>(
        &mut self,
        reader: &mut TreeReader<'a>,
        value: &'a Value,
    ) -> Result<(), TreeError> {
        *self = Self::read_new(reader, value)?;
        Ok(())
    }

    fn read_new<'a>(reader: &mut TreeReader<'a>, value: &'a Value) -> Result<Self, TreeError> {
        let mut set = Self::new();
        read_set(reader, value, |element| set.insert(element))?;
        Ok(set)
    }
}

#[cfg(feature = "std")]
impl<T, S> TreeCodec for std::collections::HashSet<T, S>
where
    T: TreeSetElement + Eq + core::hash::Hash,
    S: core::hash::BuildHasher + Default,
{
    fn write(&mut self, writer: &mut TreeWriter) -> Result<Value, TreeError> {
        write_set(self.iter(), writer)
    }

    fn read_into<'a>(
        &mut self,
        reader: &mut TreeReader<'a>,
        value: &'a Value,
    ) -> Result<(), TreeError> {
        *self = Self::read_new(reader, value)?;
        Ok(())
    }

    fn read_new<'a>(reader: &mut TreeReader<'a>, value: &'a Value) -> Result<Self, TreeError> {
        let mut set = Self::default();
        read_set(reader, value, |element| set.insert(element))?;
        Ok(set)
    }
}

/// The table of a dictionary's entries, values written in the UTF-8 order of their keys.
fn write_map<'m, K: TreeKey + 'm, V: TreeCodec + 'm>(
    entries: impl Iterator<Item = (&'m K, &'m mut V)>,
    writer: &mut TreeWriter,
) -> Result<Value, TreeError> {
    let mut encoded = Vec::new();
    for (key, value) in entries {
        encoded.push((key.encode_key()?, value));
    }
    encoded.sort_by(|left, right| left.0.cmp(&right.0));
    let mut table = Table::new();
    for (key, value) in encoded {
        let tree = value
            .write(writer)
            .map_err(|error| error.at(&key_segment(&key), false))?;
        table.insert(key, tree);
    }
    Ok(Value::Table(table))
}

/// Reads each entry of a stored dictionary through `insert`, which is false for a key that
/// decodes to one already read.
fn read_map<'a, K: TreeKey, V: TreeCodec>(
    reader: &mut TreeReader<'a>,
    value: &'a Value,
    mut insert: impl FnMut(K, V) -> bool,
) -> Result<(), TreeError> {
    for (key, item) in table_of(value)? {
        K::decode_key(key)
            .and_then(|decoded| {
                let element = V::read_new(reader, item)?;
                if insert(decoded, element) {
                    Ok(())
                } else {
                    Err(duplicate("the key"))
                }
            })
            .map_err(|error| reader.element_error(error, &key_segment(key)))?;
    }
    Ok(())
}

impl<K: TreeKey + Ord, V: TreeCodec> TreeCodec for BTreeMap<K, V> {
    fn write(&mut self, writer: &mut TreeWriter) -> Result<Value, TreeError> {
        write_map(self.iter_mut(), writer)
    }

    fn read_into<'a>(
        &mut self,
        reader: &mut TreeReader<'a>,
        value: &'a Value,
    ) -> Result<(), TreeError> {
        *self = Self::read_new(reader, value)?;
        Ok(())
    }

    fn read_new<'a>(reader: &mut TreeReader<'a>, value: &'a Value) -> Result<Self, TreeError> {
        let mut map = Self::new();
        read_map(reader, value, |key, element| {
            map.insert(key, element).is_none()
        })?;
        Ok(map)
    }
}

#[cfg(feature = "std")]
impl<K, V, S> TreeCodec for std::collections::HashMap<K, V, S>
where
    K: TreeKey + Eq + core::hash::Hash,
    V: TreeCodec,
    S: core::hash::BuildHasher + Default,
{
    fn write(&mut self, writer: &mut TreeWriter) -> Result<Value, TreeError> {
        write_map(self.iter_mut(), writer)
    }

    fn read_into<'a>(
        &mut self,
        reader: &mut TreeReader<'a>,
        value: &'a Value,
    ) -> Result<(), TreeError> {
        *self = Self::read_new(reader, value)?;
        Ok(())
    }

    fn read_new<'a>(reader: &mut TreeReader<'a>, value: &'a Value) -> Result<Self, TreeError> {
        let mut map = Self::default();
        read_map(reader, value, |key, element| {
            map.insert(key, element).is_none()
        })?;
        Ok(map)
    }
}

#[cfg(test)]
#[path = "tests/collections.rs"]
mod tests;
