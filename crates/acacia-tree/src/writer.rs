//! The state of one value-tree write and the reserved-key encodings codecs build on.
//!
//! Reserved keys start with `$`, which no field name can: `{"$null": true}` is null, a
//! reference object's first occurrence carries `$id` and `$type`, a later one is
//! `{"$ref": id}`, and a type whose version is not 1 stores it in `$version`. A dictionary
//! key that starts with `$` is written with one more `$` in front.

use crate::codec::TreeCodec;
use crate::error::TreeError;
use acacia_binary::binary_value::encode_table;
use acacia_binary::{Table, Value};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cmp::Ordering;

pub const NULL_KEY: &str = "$null";
pub const ID_KEY: &str = "$id";
pub const TYPE_KEY: &str = "$type";
pub const REF_KEY: &str = "$ref";
pub const VERSION_KEY: &str = "$version";

/// The deepest object nesting a write or read follows; a by-value cycle stops here.
pub const MAX_DEPTH: usize = 64;

/// One write: the ids handed to reference objects so far, and how deep the objects nest.
#[derive(Debug, Default)]
pub struct TreeWriter {
    ids: BTreeMap<usize, i64>,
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

    /// The id of the reference object at `identity` (its allocation address), if written.
    pub fn id_of(&self, identity: usize) -> Option<i64> {
        self.ids.get(&identity).copied()
    }

    /// Gives a reference object its id before its fields are written, so a cycle back to it
    /// becomes a `$ref`. Ids count from 1 in write order, which is the byte order.
    pub fn add_id(&mut self, identity: usize) -> i64 {
        let id = i64::try_from(self.ids.len()).unwrap_or(i64::MAX - 1) + 1;
        self.ids.insert(identity, id);
        id
    }

    /// Writes one field under `key`, with `key` in the path of any failure.
    pub fn field<T: TreeCodec>(
        &mut self,
        table: &mut Table,
        key: &str,
        value: &mut T,
    ) -> Result<(), TreeError> {
        let tree = value.write(self).map_err(|error| error.at(key, false))?;
        table.insert(key.to_string(), tree);
        Ok(())
    }

    /// The elements of a set of reference objects in the order they are written, so two
    /// sets of equal objects write the same bytes whatever order they were added in.
    /// Objects already written come first, by id; the rest follow by the bytes each one
    /// would write next, which runs its before-save hook once more. An object the write is
    /// inside of is a `$ref` there, so a set in a cycle orders without writing the cycle
    /// again. Equal bytes keep the set's order.
    pub fn order_reference_set<T: TreeCodec>(&self, items: Vec<T>) -> Result<Vec<T>, TreeError> {
        let mut keyed = Vec::with_capacity(items.len());
        for (index, mut item) in items.into_iter().enumerate() {
            let entry = match item.identity().and_then(|identity| self.id_of(identity)) {
                Some(id) => (id, Vec::new(), index, item),
                None => {
                    let bytes = self.written_next(&mut item, index)?;
                    (i64::MAX, bytes, index, item)
                }
            };
            keyed.push(entry);
        }
        keyed.sort_by(|left, right| {
            left.0
                .cmp(&right.0)
                .then_with(|| left.1.cmp(&right.1))
                .then_with(|| left.2.cmp(&right.2))
        });
        Ok(keyed.into_iter().map(|entry| entry.3).collect())
    }

    /// The bytes `item` writes from where this write stands: same ids, same depth.
    fn written_next<T: TreeCodec>(&self, item: &mut T, index: usize) -> Result<Vec<u8>, TreeError> {
        let mut next = Self {
            ids: self.ids.clone(),
            depth: self.depth,
        };
        let tree = item
            .write(&mut next)
            .map_err(|error| error.at(&index_segment(index), false))?;
        if is_null(&tree) {
            return Ok(Vec::new());
        }
        let mut wrapper = Table::new();
        wrapper.insert(String::from("v"), tree);
        encode_table(&wrapper).map_err(|error| TreeError::new(error.to_string()))
    }
}

/// Adds `$version` when the type's version is not 1.
pub fn version(table: &mut Table, version: i32) {
    if version != 1 {
        table.insert(VERSION_KEY.to_string(), Value::Integer(i64::from(version)));
    }
}

/// The first occurrence of a reference object: its fields plus `$id` and `$type`.
pub fn identify(mut fields: Table, id: i64, type_name: &str) -> Value {
    fields.insert(ID_KEY.to_string(), Value::Integer(id));
    fields.insert(TYPE_KEY.to_string(), Value::String(type_name.to_string()));
    Value::Table(fields)
}

/// A later occurrence of a reference object.
pub fn reference(id: i64) -> Value {
    let mut table = Table::new();
    table.insert(REF_KEY.to_string(), Value::Integer(id));
    Value::Table(table)
}

/// Null, for an `Option`, a nullable collection or a nullable reference.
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
/// UTF-8 bytes. Sets of reference objects use [`TreeWriter::order_reference_set`].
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
    rank(left)
        .cmp(&rank(right))
        .then_with(|| match (left, right) {
            (Value::Integer(left), Value::Integer(right)) => left.cmp(right),
            (Value::String(left), Value::String(right)) => left.as_bytes().cmp(right.as_bytes()),
            _ => Ordering::Equal,
        })
}

#[cfg(test)]
mod tests {
    use super::{TreeWriter, is_null, key_of, key_segment, null, sort_set};
    use acacia_binary::Value;
    use alloc::string::String;
    use alloc::vec;

    #[test]
    fn depth_stops_past_sixty_four_objects() {
        let mut writer = TreeWriter::new();
        for _ in 0..64 {
            writer.enter().expect("within the limit");
        }
        let error = writer.enter().expect_err("one past the limit");
        assert_eq!(
            error.detail(),
            "objects nest deeper than 64 levels; a by-value class may refer back to itself."
        );
    }

    #[test]
    fn ids_count_from_one_in_write_order() {
        let mut writer = TreeWriter::new();
        assert_eq!(writer.add_id(40), 1);
        assert_eq!(writer.add_id(8), 2);
        assert_eq!(writer.id_of(40), Some(1));
        assert_eq!(writer.id_of(9), None);
    }

    #[test]
    fn keys_escape_a_leading_dollar_and_quotes() {
        assert_eq!(key_of("$gold"), "$$gold");
        assert_eq!(key_of("wood"), "wood");
        assert_eq!(key_segment("say \"hi\""), "[\"say \\\"hi\\\"\"]");
    }

    #[test]
    fn sets_sort_null_then_integers_then_utf8_strings() {
        let mut items = vec![
            Value::String(String::from("zeta")),
            Value::Integer(7),
            null(),
            Value::String(String::from("Alpha")),
            Value::Integer(-2),
        ];
        sort_set(&mut items);
        assert!(is_null(&items[0]));
        assert_eq!(items[1], Value::Integer(-2));
        assert_eq!(items[2], Value::Integer(7));
        assert_eq!(items[3], Value::String(String::from("Alpha")));
        assert_eq!(items[4], Value::String(String::from("zeta")));
    }
}
