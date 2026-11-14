//! Types this crate does not own, read and written through their serde impls under the
//! managed read rules, so a third-party field lives in the same tree a C# type reads.
//!
//! A write maps serde's data model to the native stored forms: finite floats, a `char` as
//! one UTF-16 unit, `None` and `()` as `{"$null": true}`, a unit variant by name, a
//! data-carrying variant as `{"Variant": payload}`, a sequence or tuple as an array, map
//! keys by the dictionary key rules, struct fields in UTF-8 key order.
//!
//! A read works like a generated read into the current value: a struct keeps each field
//! the stored table does not name, while a map, sequence or leaf is replaced whole. A
//! struct key the type does not read fails a Strict read and is dropped by a Lenient one;
//! a Lenient read whose value breaks a rule takes the stored struct keys one at a time and
//! keeps the current value of each key that does not read.
//!
//! A type keeps only the rules its serde impl gives it: no former names, version or hooks,
//! the same as a managed type the generator does not own. A new nested value (`None` to
//! `Some`, an added element) is built by serde, so its missing keys follow
//! `#[serde(default)]`. A `HashSet` is a sequence to serde and writes in iteration order.

mod de;
mod ser;

use crate::error::TreeError;
use crate::reader::{LoadMode, TreeReader, lookup};
use crate::writer::{TreeWriter, is_null};
use acacia_binary::{Table, Value};
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;
use de::{State, TreeDeserializer};
use ser::NodeSerializer;
use serde::Serialize;
use serde::de::DeserializeOwned;

impl serde::ser::Error for TreeError {
    fn custom<T: fmt::Display>(message: T) -> Self {
        Self::new(message.to_string())
    }
}

impl serde::de::Error for TreeError {
    fn custom<T: fmt::Display>(message: T) -> Self {
        Self::new(message.to_string())
    }
}

/// A written value that remembers which tables are structs, the tables a read overlays key
/// by key.
#[derive(Clone)]
enum Node {
    Value(Value),
    Struct(BTreeMap<String, Node>),
}

impl Node {
    fn into_value(self) -> Value {
        match self {
            Self::Value(value) => value,
            Self::Struct(fields) => Value::Table(
                fields
                    .into_iter()
                    .map(|(key, node)| (key, node.into_value()))
                    .collect(),
            ),
        }
    }

    fn to_value(&self) -> Value {
        self.clone().into_value()
    }
}

/// The tree of `value`.
pub fn write<T: Serialize + ?Sized>(
    value: &T,
    writer: &mut TreeWriter,
) -> Result<Value, TreeError> {
    value
        .serialize(NodeSerializer { writer })
        .map(Node::into_value)
}

/// Writes `value` under `key`, with `key` in the path of any failure.
pub fn write_field<T: Serialize + ?Sized>(
    writer: &mut TreeWriter,
    table: &mut Table,
    key: &str,
    value: &T,
) -> Result<(), TreeError> {
    let tree = write(value, writer).map_err(|error| error.at(key, false))?;
    table.insert(key.to_string(), tree);
    Ok(())
}

/// Reads `stored` into `value` by the rules of the reader's mode.
pub fn read_into<T: Serialize + DeserializeOwned>(
    value: &mut T,
    reader: &TreeReader<'_>,
    stored: &Value,
) -> Result<(), TreeError> {
    let current = value
        .serialize(NodeSerializer {
            writer: &mut TreeWriter::new(),
        })
        .ok();
    let merged = match &current {
        Some(node) => overlay(node, stored),
        None => stored.clone(),
    };
    let error = match deserialize(&merged, reader.mode()) {
        Ok(read) => {
            *value = read;
            return Ok(());
        }
        Err(error) => error,
    };
    match (reader.mode(), current, stored) {
        (LoadMode::Lenient, Some(mut root @ Node::Struct(_)), Value::Table(table))
            if !is_null(stored) =>
        {
            accept_keys::<T>(&mut root, &mut Vec::new(), table);
            *value = deserialize(&root.into_value(), LoadMode::Lenient)?;
            Ok(())
        }
        _ => Err(error),
    }
}

/// Reads the field stored under `key`, or else under the first of its former names
/// present, as [`TreeReader::field`] reads a native field.
pub fn read_field<'a, T: Serialize + DeserializeOwned>(
    reader: &mut TreeReader<'a>,
    table: &'a Table,
    found: &mut usize,
    key: &str,
    former: &[&str],
    value: &mut T,
) -> Result<(), TreeError> {
    read_stored_field(reader, table, found, key, former, false, value)
}

/// [`read_field`] for an upgradable type, as [`TreeReader::upgradable_field`]: a name
/// that is not a member of the field's enum leaves the field as it is.
pub fn read_upgradable_field<'a, T: Serialize + DeserializeOwned>(
    reader: &mut TreeReader<'a>,
    table: &'a Table,
    found: &mut usize,
    key: &str,
    former: &[&str],
    value: &mut T,
) -> Result<(), TreeError> {
    read_stored_field(reader, table, found, key, former, true, value)
}

fn read_stored_field<'a, T: Serialize + DeserializeOwned>(
    reader: &mut TreeReader<'a>,
    table: &'a Table,
    found: &mut usize,
    key: &str,
    former: &[&str],
    upgradable: bool,
    value: &mut T,
) -> Result<(), TreeError> {
    let Some(stored) = lookup(table, key, former) else {
        return Ok(());
    };
    *found += 1;
    match read_into(value, reader, stored) {
        Ok(()) => Ok(()),
        Err(error) if upgradable && error.is_unknown_enum_name() => Ok(()),
        Err(error) => reader.field_error(error, key),
    }
}

fn deserialize<T: DeserializeOwned>(value: &Value, mode: LoadMode) -> Result<T, TreeError> {
    let mut state = State::new(mode);
    T::deserialize(TreeDeserializer {
        value,
        state: &mut state,
    })
}

/// `stored` read over `current`: a struct takes each stored key over its own and keeps
/// the rest; anything else is replaced whole.
fn overlay(current: &Node, stored: &Value) -> Value {
    match (current, stored) {
        (Node::Struct(fields), Value::Table(table)) if !is_null(stored) => {
            let mut merged: Table = fields
                .iter()
                .filter(|(key, _)| !table.contains_key(*key))
                .map(|(key, node)| (key.clone(), node.to_value()))
                .collect();
            for (key, value) in table {
                let item = match fields.get(key) {
                    Some(node) => overlay(node, value),
                    None => value.clone(),
                };
                merged.insert(key.clone(), item);
            }
            Value::Table(merged)
        }
        _ => stored.clone(),
    }
}

/// Takes the keys of `stored`, the table for the struct at `path` under `root`, one at a
/// time, keeping each one the whole value still reads with; a struct key recurses.
fn accept_keys<T: DeserializeOwned>(root: &mut Node, path: &mut Vec<String>, stored: &Table) {
    for (key, value) in stored {
        let Some(fields) = fields_at(root, path) else {
            return;
        };
        if let (Some(Node::Struct(_)), Value::Table(table)) = (fields.get(key), value)
            && !is_null(value)
        {
            path.push(key.clone());
            accept_keys::<T>(root, path, table);
            path.pop();
            continue;
        }
        let previous = fields.insert(key.clone(), Node::Value(value.clone()));
        if deserialize::<T>(&root.to_value(), LoadMode::Lenient).is_ok() {
            continue;
        }
        if let Some(fields) = fields_at(root, path) {
            match previous {
                Some(node) => fields.insert(key.clone(), node),
                None => fields.remove(key),
            };
        }
    }
}

/// The fields of the struct at `path` under `root`.
fn fields_at<'n>(root: &'n mut Node, path: &[String]) -> Option<&'n mut BTreeMap<String, Node>> {
    let node = path.iter().try_fold(root, |node, key| match node {
        Node::Struct(fields) => fields.get_mut(key),
        Node::Value(_) => None,
    })?;
    match node {
        Node::Struct(fields) => Some(fields),
        Node::Value(_) => None,
    }
}
