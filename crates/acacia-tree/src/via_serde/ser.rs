//! The write half of the bridge: serde's data model in the stored forms the native codecs
//! write, into a [`Node`] tree that keeps struct tables apart from map tables.

use super::Node;
use crate::error::TreeError;
use crate::leaves::char_value;
use crate::reader::duplicate;
use crate::values::{double_value, single_value};
use crate::writer::{TreeWriter, index_segment, key_of, key_segment, null};
use acacia_binary::{Table, Value};
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use serde::ser::{self, Impossible, Serialize};

/// Serializes one value of a write.
pub(super) struct NodeSerializer<'w> {
    pub(super) writer: &'w mut TreeWriter,
}

fn leaf(value: Value) -> Result<Node, TreeError> {
    Ok(Node::Value(value))
}

fn wide_integer() -> TreeError {
    TreeError::new("128-bit integers have no stored form.")
}

/// A data-carrying enum variant: `{"Variant": payload}`.
fn variant_table(variant: &str, payload: Value) -> Value {
    let mut table = Table::new();
    table.insert(variant.to_string(), payload);
    Value::Table(table)
}

impl<'w> ser::Serializer for NodeSerializer<'w> {
    type Ok = Node;
    type Error = TreeError;
    type SerializeSeq = Elements<'w>;
    type SerializeTuple = Elements<'w>;
    type SerializeTupleStruct = Elements<'w>;
    type SerializeTupleVariant = Elements<'w>;
    type SerializeMap = Entries<'w>;
    type SerializeStruct = Fields<'w>;
    type SerializeStructVariant = Fields<'w>;

    fn is_human_readable(&self) -> bool {
        true
    }

    fn serialize_bool(self, value: bool) -> Result<Node, TreeError> {
        leaf(Value::Boolean(value))
    }

    fn serialize_i8(self, value: i8) -> Result<Node, TreeError> {
        self.serialize_i64(i64::from(value))
    }

    fn serialize_i16(self, value: i16) -> Result<Node, TreeError> {
        self.serialize_i64(i64::from(value))
    }

    fn serialize_i32(self, value: i32) -> Result<Node, TreeError> {
        self.serialize_i64(i64::from(value))
    }

    fn serialize_i64(self, value: i64) -> Result<Node, TreeError> {
        leaf(Value::Integer(value))
    }

    fn serialize_i128(self, _: i128) -> Result<Node, TreeError> {
        Err(wide_integer())
    }

    fn serialize_u8(self, value: u8) -> Result<Node, TreeError> {
        self.serialize_i64(i64::from(value))
    }

    fn serialize_u16(self, value: u16) -> Result<Node, TreeError> {
        self.serialize_i64(i64::from(value))
    }

    fn serialize_u32(self, value: u32) -> Result<Node, TreeError> {
        self.serialize_i64(i64::from(value))
    }

    /// The managed `ulong` keeps its bit pattern.
    fn serialize_u64(self, value: u64) -> Result<Node, TreeError> {
        leaf(Value::Integer(value as i64))
    }

    fn serialize_u128(self, _: u128) -> Result<Node, TreeError> {
        Err(wide_integer())
    }

    fn serialize_f32(self, value: f32) -> Result<Node, TreeError> {
        single_value(value).map(Node::Value)
    }

    fn serialize_f64(self, value: f64) -> Result<Node, TreeError> {
        double_value(value).map(Node::Value)
    }

    fn serialize_char(self, value: char) -> Result<Node, TreeError> {
        char_value(value).map(Node::Value)
    }

    fn serialize_str(self, value: &str) -> Result<Node, TreeError> {
        leaf(Value::String(value.to_string()))
    }

    fn serialize_bytes(self, value: &[u8]) -> Result<Node, TreeError> {
        let items = value.iter().map(|byte| Value::Integer(i64::from(*byte)));
        leaf(Value::Array(items.collect()))
    }

    fn serialize_none(self) -> Result<Node, TreeError> {
        leaf(null())
    }

    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<Node, TreeError> {
        value.serialize(self)
    }

    fn serialize_unit(self) -> Result<Node, TreeError> {
        leaf(null())
    }

    fn serialize_unit_struct(self, _: &'static str) -> Result<Node, TreeError> {
        leaf(null())
    }

    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
    ) -> Result<Node, TreeError> {
        leaf(Value::String(variant.to_string()))
    }

    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        value: &T,
    ) -> Result<Node, TreeError> {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<Node, TreeError> {
        let payload = value
            .serialize(NodeSerializer {
                writer: self.writer,
            })
            .map_err(|error| error.at(variant, false))?;
        leaf(variant_table(variant, payload.into_value()))
    }

    fn serialize_seq(self, length: Option<usize>) -> Result<Elements<'w>, TreeError> {
        Ok(Elements::new(self.writer, length.unwrap_or(0), None))
    }

    fn serialize_tuple(self, length: usize) -> Result<Elements<'w>, TreeError> {
        Ok(Elements::new(self.writer, length, None))
    }

    fn serialize_tuple_struct(
        self,
        _: &'static str,
        length: usize,
    ) -> Result<Elements<'w>, TreeError> {
        Ok(Elements::new(self.writer, length, None))
    }

    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        length: usize,
    ) -> Result<Elements<'w>, TreeError> {
        Ok(Elements::new(self.writer, length, Some(variant)))
    }

    fn serialize_map(self, _: Option<usize>) -> Result<Entries<'w>, TreeError> {
        Ok(Entries {
            writer: self.writer,
            table: Table::new(),
            key: None,
        })
    }

    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Fields<'w>, TreeError> {
        Fields::new(self.writer, None)
    }

    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        _: usize,
    ) -> Result<Fields<'w>, TreeError> {
        Fields::new(self.writer, Some(variant))
    }
}

/// A sequence, tuple or tuple variant: an array.
pub(super) struct Elements<'w> {
    writer: &'w mut TreeWriter,
    items: Vec<Value>,
    variant: Option<&'static str>,
}

impl<'w> Elements<'w> {
    fn new(writer: &'w mut TreeWriter, length: usize, variant: Option<&'static str>) -> Self {
        Self {
            writer,
            items: Vec::with_capacity(length),
            variant,
        }
    }

    fn push<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), TreeError> {
        let index = self.items.len();
        let node = value
            .serialize(NodeSerializer {
                writer: self.writer,
            })
            .map_err(|error| {
                let error = error.at(&index_segment(index), false);
                match self.variant {
                    Some(variant) => error.at(variant, false),
                    None => error,
                }
            })?;
        self.items.push(node.into_value());
        Ok(())
    }

    fn finish(self) -> Result<Node, TreeError> {
        let items = Value::Array(self.items);
        leaf(match self.variant {
            Some(variant) => variant_table(variant, items),
            None => items,
        })
    }
}

impl ser::SerializeSeq for Elements<'_> {
    type Ok = Node;
    type Error = TreeError;

    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), TreeError> {
        self.push(value)
    }

    fn end(self) -> Result<Node, TreeError> {
        self.finish()
    }
}

impl ser::SerializeTuple for Elements<'_> {
    type Ok = Node;
    type Error = TreeError;

    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), TreeError> {
        self.push(value)
    }

    fn end(self) -> Result<Node, TreeError> {
        self.finish()
    }
}

impl ser::SerializeTupleStruct for Elements<'_> {
    type Ok = Node;
    type Error = TreeError;

    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), TreeError> {
        self.push(value)
    }

    fn end(self) -> Result<Node, TreeError> {
        self.finish()
    }
}

impl ser::SerializeTupleVariant for Elements<'_> {
    type Ok = Node;
    type Error = TreeError;

    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), TreeError> {
        self.push(value)
    }

    fn end(self) -> Result<Node, TreeError> {
        self.finish()
    }
}

/// A map: a table under the native dictionary key rules.
pub(super) struct Entries<'w> {
    writer: &'w mut TreeWriter,
    table: Table,
    key: Option<String>,
}

impl ser::SerializeMap for Entries<'_> {
    type Ok = Node;
    type Error = TreeError;

    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), TreeError> {
        self.key = Some(key.serialize(KeySerializer)?);
        Ok(())
    }

    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), TreeError> {
        let key = self
            .key
            .take()
            .ok_or_else(|| TreeError::new("a map value came before its key."))?;
        let segment = key_segment(&key);
        let node = value
            .serialize(NodeSerializer {
                writer: self.writer,
            })
            .map_err(|error| error.at(&segment, false))?;
        match self.table.insert(key, node.into_value()) {
            Some(_) => Err(duplicate("the key").at(&segment, false)),
            None => Ok(()),
        }
    }

    fn end(self) -> Result<Node, TreeError> {
        leaf(Value::Table(self.table))
    }
}

/// A struct or struct variant: an object, which counts toward the nesting limit.
pub(super) struct Fields<'w> {
    writer: &'w mut TreeWriter,
    fields: BTreeMap<String, Node>,
    variant: Option<&'static str>,
}

impl<'w> Fields<'w> {
    fn new(writer: &'w mut TreeWriter, variant: Option<&'static str>) -> Result<Self, TreeError> {
        writer.enter()?;
        Ok(Self {
            writer,
            fields: BTreeMap::new(),
            variant,
        })
    }

    fn field<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), TreeError> {
        let node = if key.starts_with('$') {
            Err(TreeError::new(format!(
                "Field name '{key}' starts with '$', which is reserved."
            )))
        } else {
            value.serialize(NodeSerializer {
                writer: self.writer,
            })
        };
        let node = node.map_err(|error| {
            let error = error.at(key, false);
            match self.variant {
                Some(variant) => error.at(variant, false),
                None => error,
            }
        })?;
        self.fields.insert(key.to_string(), node);
        Ok(())
    }

    fn finish(self) -> Result<Node, TreeError> {
        self.writer.exit();
        let node = Node::Struct(self.fields);
        Ok(match self.variant {
            Some(variant) => Node::Value(variant_table(variant, node.into_value())),
            None => node,
        })
    }
}

impl ser::SerializeStruct for Fields<'_> {
    type Ok = Node;
    type Error = TreeError;

    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), TreeError> {
        self.field(key, value)
    }

    fn end(self) -> Result<Node, TreeError> {
        self.finish()
    }
}

impl ser::SerializeStructVariant for Fields<'_> {
    type Ok = Node;
    type Error = TreeError;

    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), TreeError> {
        self.field(key, value)
    }

    fn end(self) -> Result<Node, TreeError> {
        self.finish()
    }
}

/// A map key as stored: text with one more `$` in front of a leading `$`, an integer in
/// canonical decimal, a unit variant by name.
struct KeySerializer;

fn bad_key() -> TreeError {
    TreeError::new("Dictionary keys must be text, integers or enum members.")
}

impl ser::Serializer for KeySerializer {
    type Ok = String;
    type Error = TreeError;
    type SerializeSeq = Impossible<String, TreeError>;
    type SerializeTuple = Impossible<String, TreeError>;
    type SerializeTupleStruct = Impossible<String, TreeError>;
    type SerializeTupleVariant = Impossible<String, TreeError>;
    type SerializeMap = Impossible<String, TreeError>;
    type SerializeStruct = Impossible<String, TreeError>;
    type SerializeStructVariant = Impossible<String, TreeError>;

    fn is_human_readable(&self) -> bool {
        true
    }

    fn serialize_bool(self, _: bool) -> Result<String, TreeError> {
        Err(bad_key())
    }

    fn serialize_i8(self, value: i8) -> Result<String, TreeError> {
        Ok(value.to_string())
    }

    fn serialize_i16(self, value: i16) -> Result<String, TreeError> {
        Ok(value.to_string())
    }

    fn serialize_i32(self, value: i32) -> Result<String, TreeError> {
        Ok(value.to_string())
    }

    fn serialize_i64(self, value: i64) -> Result<String, TreeError> {
        Ok(value.to_string())
    }

    fn serialize_u8(self, value: u8) -> Result<String, TreeError> {
        Ok(value.to_string())
    }

    fn serialize_u16(self, value: u16) -> Result<String, TreeError> {
        Ok(value.to_string())
    }

    fn serialize_u32(self, value: u32) -> Result<String, TreeError> {
        Ok(value.to_string())
    }

    fn serialize_u64(self, value: u64) -> Result<String, TreeError> {
        Ok(value.to_string())
    }

    fn serialize_f32(self, _: f32) -> Result<String, TreeError> {
        Err(bad_key())
    }

    fn serialize_f64(self, _: f64) -> Result<String, TreeError> {
        Err(bad_key())
    }

    fn serialize_char(self, value: char) -> Result<String, TreeError> {
        Ok(key_of(&value.to_string()))
    }

    fn serialize_str(self, value: &str) -> Result<String, TreeError> {
        Ok(key_of(value))
    }

    fn serialize_bytes(self, _: &[u8]) -> Result<String, TreeError> {
        Err(bad_key())
    }

    fn serialize_none(self) -> Result<String, TreeError> {
        Err(bad_key())
    }

    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<String, TreeError> {
        value.serialize(self)
    }

    fn serialize_unit(self) -> Result<String, TreeError> {
        Err(bad_key())
    }

    fn serialize_unit_struct(self, _: &'static str) -> Result<String, TreeError> {
        Err(bad_key())
    }

    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
    ) -> Result<String, TreeError> {
        Ok(variant.to_string())
    }

    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        value: &T,
    ) -> Result<String, TreeError> {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: &T,
    ) -> Result<String, TreeError> {
        Err(bad_key())
    }

    fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, TreeError> {
        Err(bad_key())
    }

    fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, TreeError> {
        Err(bad_key())
    }

    fn serialize_tuple_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleStruct, TreeError> {
        Err(bad_key())
    }

    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleVariant, TreeError> {
        Err(bad_key())
    }

    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, TreeError> {
        Err(bad_key())
    }

    fn serialize_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStruct, TreeError> {
        Err(bad_key())
    }

    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStructVariant, TreeError> {
        Err(bad_key())
    }
}
