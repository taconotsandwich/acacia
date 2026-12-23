//! The state of one value-tree write and the reserved-key encodings codecs build on.
//!
//! Reserved keys start with `$`, which no field name can: `{"$null": true}` is null, and a
//! type with a nondefault version stores it in `$version`. A dictionary key that starts with
//! `$` is written with one more `$` in front.

use crate::codec::TreeCodec;
use crate::error::TreeError;
use acacia_binary::{Table, Value};
use alloc::format;
use alloc::string::{String, ToString};
use core::cmp::Ordering;

pub const NULL_KEY: &str = "$null";
pub const VERSION_KEY: &str = "$version";

/// The deepest object nesting a write or read follows; a by-value cycle stops here.
pub const MAX_DEPTH: usize = 64;

/// One write: how deep the objects nest.
#[derive(Debug, Default)]
pub struct TreeWriter {
    depth: usize,
}

impl TreeWriter {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Starts writing one object's fields; fails past [`MAX_DEPTH`] levels.
    pub fn enter(&mut self) -> Result<(), TreeError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(TreeError::new(format!(
                "objects nest deeper than {MAX_DEPTH} levels; a by-value class may refer back to itself."
            )));
        }
        Ok(())
    }

    /// Ends the object [`TreeWriter::enter`] started.
    pub fn exit(&mut self) {
        self.depth -= 1;
    }

    /// Writes one field under `key`, with `key` in the path of any failure.
    pub fn field<T: TreeCodec>(&mut self, table: &mut Table, key: &str, value: &mut T) -> Result<(), TreeError> {
        let tree = value.write(self).map_err(|error| error.at(key, false))?;
        table.insert(key.to_string(), tree);
        Ok(())
    }
}

/// Adds `$version` when the type has a nondefault version.
pub fn version(table: &mut Table, version: i32) {
    if version != crate::DEFAULT_TREE_VERSION {
        table.insert(VERSION_KEY.to_string(), Value::Integer(i64::from(version)));
    }
}

/// Null, for an `Option` or a nullable collection.
pub fn null() -> Value {
    let mut table = Table::new();
    table.insert(NULL_KEY.to_string(), Value::Boolean(true));
    Value::Table(table)
}

/// Whether `value` is null: `{"$null": true}` and nothing else.
pub fn is_null(value: &Value) -> bool {
    matches!(value, Value::Table(table)
        if table.len() == 1 && matches!(table.get(NULL_KEY), Some(Value::Boolean(true))))
}

/// The path segment of an array or set element.
pub fn index_segment(index: usize) -> String {
    format!("[{index}]")
}

/// The path segment of a dictionary entry, by its stored key.
pub fn key_segment(encoded_key: &str) -> String {
    format!("[\"{}\"]", encoded_key.replace('"', "\\\""))
}

/// A text dictionary key as stored: one more `$` in front of a leading `$`.
pub fn key_of(key: &str) -> String {
    if key.starts_with('$') {
        let mut stored = String::with_capacity(key.len() + 1);
        stored.push('$');
        stored.push_str(key);
        stored
    } else {
        key.to_string()
    }
}

/// Orders encoded set elements: null first, then integers by value, then strings by their
/// UTF-8 bytes.
pub fn sort_set(items: &mut [Value]) {
    sort_set_by(items, |item| item);
}

/// Orders items by the encoded set element `key` gives for each, by the same rule as
/// [`sort_set`]; items whose keys rank equal keep their order.
pub fn sort_set_by<T>(items: &mut [T], key: impl Fn(&T) -> &Value) {
    items.sort_by(|left, right| compare_set_elements(key(left), key(right)));
}

fn compare_set_elements(left: &Value, right: &Value) -> Ordering {
    fn rank(value: &Value) -> u8 {
        match value {
            Value::Integer(_) => 1,
            Value::String(_) => 2,
            _ => 0,
        }
    }
    rank(left).cmp(&rank(right)).then_with(|| match (left, right) {
        (Value::Integer(left), Value::Integer(right)) => left.cmp(right),
        (Value::String(left), Value::String(right)) => left.as_bytes().cmp(right.as_bytes()),
        _ => Ordering::Equal,
    })
}

#[cfg(test)]
#[path = "tests/writer.rs"]
mod tests;
