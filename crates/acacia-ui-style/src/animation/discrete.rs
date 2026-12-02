//! Serde bridge encoding any [`CssProperty`] into an [`acacia_value::Value`]
//! and decoding it back for 50% discrete keyframe flips.

use std::fmt;

use acacia_value::Value;
use serde::de::{
    self, Deserialize, DeserializeSeed, Deserializer, EnumAccess, MapAccess, SeqAccess, VariantAccess, Visitor,
};
use serde::ser::{
    self, Serialize, SerializeMap, SerializeSeq, SerializeStruct, SerializeStructVariant, SerializeTuple,
    SerializeTupleStruct, SerializeTupleVariant, Serializer,
};

use crate::property::CssProperty;

const CSS_PROP_TAG: &str = "__css_prop";

#[derive(Debug)]
struct CodecError;

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("css property codec error")
    }
}

impl std::error::Error for CodecError {}

impl ser::Error for CodecError {
    fn custom<T: fmt::Display>(_msg: T) -> Self {
        Self
    }
}

impl de::Error for CodecError {
    fn custom<T: fmt::Display>(_msg: T) -> Self {
        Self
    }
}

pub(crate) fn encode_property(property: &CssProperty) -> Option<Value> {
    let payload = property.serialize(ValueSerializer).ok()?;
    Some(Value::List(vec![Value::String(CSS_PROP_TAG.to_owned()), payload]))
}

pub(crate) fn decode_property(value: &Value) -> Option<CssProperty> {
    let Value::List(items) = value else {
        return None;
    };
    let [Value::String(tag), payload] = items.as_slice() else {
        return None;
    };
    if tag != CSS_PROP_TAG {
        return None;
    }
    CssProperty::deserialize(ValueDeserializer(payload)).ok()
}

struct ValueSerializer;

impl Serializer for ValueSerializer {
    type Ok = Value;
    type Error = CodecError;
    type SerializeSeq = SeqSer;
    type SerializeTuple = SeqSer;
    type SerializeTupleStruct = SeqSer;
    type SerializeTupleVariant = VariantSeqSer;
    type SerializeMap = MapSer;
    type SerializeStruct = SeqSer;
    type SerializeStructVariant = VariantSeqSer;

    fn serialize_bool(self, v: bool) -> Result<Value, CodecError> {
        Ok(Value::Bool(v))
    }

    fn serialize_i8(self, v: i8) -> Result<Value, CodecError> {
        Ok(Value::Int(i64::from(v)))
    }

    fn serialize_i16(self, v: i16) -> Result<Value, CodecError> {
        Ok(Value::Int(i64::from(v)))
    }

    fn serialize_i32(self, v: i32) -> Result<Value, CodecError> {
        Ok(Value::Int(i64::from(v)))
    }

    fn serialize_i64(self, v: i64) -> Result<Value, CodecError> {
        Ok(Value::Int(v))
    }

    fn serialize_u8(self, v: u8) -> Result<Value, CodecError> {
        Ok(Value::Int(i64::from(v)))
    }

    fn serialize_u16(self, v: u16) -> Result<Value, CodecError> {
        Ok(Value::Int(i64::from(v)))
    }

    fn serialize_u32(self, v: u32) -> Result<Value, CodecError> {
        Ok(Value::Int(i64::from(v)))
    }

    fn serialize_u64(self, v: u64) -> Result<Value, CodecError> {
        Ok(Value::Int(v as i64))
    }

    fn serialize_f32(self, v: f32) -> Result<Value, CodecError> {
        Ok(Value::Float(f64::from(v)))
    }

    fn serialize_f64(self, v: f64) -> Result<Value, CodecError> {
        Ok(Value::Float(v))
    }

    fn serialize_char(self, v: char) -> Result<Value, CodecError> {
        Ok(Value::String(v.to_string()))
    }

    fn serialize_str(self, v: &str) -> Result<Value, CodecError> {
        Ok(Value::String(v.to_owned()))
    }

    fn serialize_bytes(self, v: &[u8]) -> Result<Value, CodecError> {
        Ok(Value::List(v.iter().map(|&b| Value::Int(i64::from(b))).collect()))
    }

    fn serialize_none(self) -> Result<Value, CodecError> {
        Ok(Value::List(Vec::new()))
    }

    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<Value, CodecError> {
        Ok(Value::List(vec![value.serialize(Self)?]))
    }

    fn serialize_unit(self) -> Result<Value, CodecError> {
        Ok(Value::Bool(false))
    }

    fn serialize_unit_struct(self, _name: &'static str) -> Result<Value, CodecError> {
        Ok(Value::Bool(false))
    }

    fn serialize_unit_variant(
        self,
        _name: &'static str,
        variant_index: u32,
        _v: &'static str,
    ) -> Result<Value, CodecError> {
        Ok(Value::List(vec![Value::Int(i64::from(variant_index))]))
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<Value, CodecError> {
        value.serialize(self)
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _name: &'static str,
        variant_index: u32,
        _variant: &'static str,
        value: &T,
    ) -> Result<Value, CodecError> {
        Ok(Value::List(vec![
            Value::Int(i64::from(variant_index)),
            value.serialize(Self)?,
        ]))
    }

    fn serialize_seq(self, len: Option<usize>) -> Result<SeqSer, CodecError> {
        Ok(SeqSer(Vec::with_capacity(len.unwrap_or(0))))
    }

    fn serialize_tuple(self, len: usize) -> Result<SeqSer, CodecError> {
        Ok(SeqSer(Vec::with_capacity(len)))
    }

    fn serialize_tuple_struct(self, _name: &'static str, len: usize) -> Result<SeqSer, CodecError> {
        Ok(SeqSer(Vec::with_capacity(len)))
    }

    fn serialize_tuple_variant(
        self,
        _name: &'static str,
        variant_index: u32,
        _variant: &'static str,
        len: usize,
    ) -> Result<VariantSeqSer, CodecError> {
        Ok(VariantSeqSer {
            variant_index,
            items: Vec::with_capacity(len),
        })
    }

    fn serialize_map(self, len: Option<usize>) -> Result<MapSer, CodecError> {
        Ok(MapSer {
            entries: Vec::with_capacity(len.unwrap_or(0)),
            key: None,
        })
    }

    fn serialize_struct(self, _name: &'static str, len: usize) -> Result<SeqSer, CodecError> {
        Ok(SeqSer(Vec::with_capacity(len)))
    }

    fn serialize_struct_variant(
        self,
        _name: &'static str,
        variant_index: u32,
        _variant: &'static str,
        len: usize,
    ) -> Result<VariantSeqSer, CodecError> {
        Ok(VariantSeqSer {
            variant_index,
            items: Vec::with_capacity(len),
        })
    }
}

struct SeqSer(Vec<Value>);

impl SerializeSeq for SeqSer {
    type Ok = Value;
    type Error = CodecError;
    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), CodecError> {
        self.0.push(value.serialize(ValueSerializer)?);
        Ok(())
    }
    fn end(self) -> Result<Value, CodecError> {
        Ok(Value::List(self.0))
    }
}

impl SerializeTuple for SeqSer {
    type Ok = Value;
    type Error = CodecError;
    fn serialize_element<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), CodecError> {
        SerializeSeq::serialize_element(self, value)
    }
    fn end(self) -> Result<Value, CodecError> {
        Ok(Value::List(self.0))
    }
}

impl SerializeTupleStruct for SeqSer {
    type Ok = Value;
    type Error = CodecError;
    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), CodecError> {
        SerializeSeq::serialize_element(self, value)
    }
    fn end(self) -> Result<Value, CodecError> {
        Ok(Value::List(self.0))
    }
}

impl SerializeStruct for SeqSer {
    type Ok = Value;
    type Error = CodecError;
    fn serialize_field<T: ?Sized + Serialize>(&mut self, _key: &'static str, value: &T) -> Result<(), CodecError> {
        SerializeSeq::serialize_element(self, value)
    }
    fn end(self) -> Result<Value, CodecError> {
        Ok(Value::List(self.0))
    }
}

struct VariantSeqSer {
    variant_index: u32,
    items: Vec<Value>,
}

impl SerializeTupleVariant for VariantSeqSer {
    type Ok = Value;
    type Error = CodecError;
    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), CodecError> {
        self.items.push(value.serialize(ValueSerializer)?);
        Ok(())
    }
    fn end(self) -> Result<Value, CodecError> {
        Ok(Value::List(vec![
            Value::Int(i64::from(self.variant_index)),
            Value::List(self.items),
        ]))
    }
}

impl SerializeStructVariant for VariantSeqSer {
    type Ok = Value;
    type Error = CodecError;
    fn serialize_field<T: ?Sized + Serialize>(&mut self, _key: &'static str, value: &T) -> Result<(), CodecError> {
        self.items.push(value.serialize(ValueSerializer)?);
        Ok(())
    }
    fn end(self) -> Result<Value, CodecError> {
        Ok(Value::List(vec![
            Value::Int(i64::from(self.variant_index)),
            Value::List(self.items),
        ]))
    }
}

struct MapSer {
    entries: Vec<Value>,
    key: Option<Value>,
}

impl SerializeMap for MapSer {
    type Ok = Value;
    type Error = CodecError;
    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), CodecError> {
        self.key = Some(key.serialize(ValueSerializer)?);
        Ok(())
    }
    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), CodecError> {
        let key = self.key.take().ok_or(CodecError)?;
        self.entries
            .push(Value::List(vec![key, value.serialize(ValueSerializer)?]));
        Ok(())
    }
    fn end(self) -> Result<Value, CodecError> {
        Ok(Value::List(self.entries))
    }
}

struct ValueDeserializer<'de>(&'de Value);

impl<'de> Deserializer<'de> for ValueDeserializer<'de> {
    type Error = CodecError;

    fn deserialize_any<V: Visitor<'de>>(self, _visitor: V) -> Result<V::Value, CodecError> {
        Err(CodecError)
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CodecError> {
        match self.0 {
            Value::Bool(v) => visitor.visit_bool(*v),
            _ => Err(CodecError),
        }
    }

    fn deserialize_i8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CodecError> {
        match self.0 {
            Value::Int(v) => visitor.visit_i8(*v as i8),
            _ => Err(CodecError),
        }
    }

    fn deserialize_i16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CodecError> {
        match self.0 {
            Value::Int(v) => visitor.visit_i16(*v as i16),
            _ => Err(CodecError),
        }
    }

    fn deserialize_i32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CodecError> {
        match self.0 {
            Value::Int(v) => visitor.visit_i32(*v as i32),
            _ => Err(CodecError),
        }
    }

    fn deserialize_i64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CodecError> {
        match self.0 {
            Value::Int(v) => visitor.visit_i64(*v),
            _ => Err(CodecError),
        }
    }

    fn deserialize_u8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CodecError> {
        match self.0 {
            Value::Int(v) => visitor.visit_u8(*v as u8),
            _ => Err(CodecError),
        }
    }

    fn deserialize_u16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CodecError> {
        match self.0 {
            Value::Int(v) => visitor.visit_u16(*v as u16),
            _ => Err(CodecError),
        }
    }

    fn deserialize_u32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CodecError> {
        match self.0 {
            Value::Int(v) => visitor.visit_u32(*v as u32),
            _ => Err(CodecError),
        }
    }

    fn deserialize_u64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CodecError> {
        match self.0 {
            Value::Int(v) => visitor.visit_u64(*v as u64),
            _ => Err(CodecError),
        }
    }

    fn deserialize_f32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CodecError> {
        match self.0 {
            Value::Float(v) => visitor.visit_f32(*v as f32),
            _ => Err(CodecError),
        }
    }

    fn deserialize_f64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CodecError> {
        match self.0 {
            Value::Float(v) => visitor.visit_f64(*v),
            _ => Err(CodecError),
        }
    }

    fn deserialize_char<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CodecError> {
        match self.0 {
            Value::String(s) => s.chars().next().ok_or(CodecError).and_then(|c| visitor.visit_char(c)),
            _ => Err(CodecError),
        }
    }

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CodecError> {
        match self.0 {
            Value::String(s) => visitor.visit_borrowed_str(s),
            _ => Err(CodecError),
        }
    }

    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CodecError> {
        self.deserialize_str(visitor)
    }

    fn deserialize_bytes<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CodecError> {
        self.deserialize_byte_buf(visitor)
    }

    fn deserialize_byte_buf<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CodecError> {
        let Value::List(items) = self.0 else {
            return Err(CodecError);
        };
        let mut bytes = Vec::with_capacity(items.len());
        for item in items {
            let Value::Int(b) = item else {
                return Err(CodecError);
            };
            bytes.push(*b as u8);
        }
        visitor.visit_byte_buf(bytes)
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CodecError> {
        let Value::List(items) = self.0 else {
            return Err(CodecError);
        };
        match items.as_slice() {
            [] => visitor.visit_none(),
            [inner] => visitor.visit_some(ValueDeserializer(inner)),
            _ => Err(CodecError),
        }
    }

    fn deserialize_unit<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CodecError> {
        visitor.visit_unit()
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(self, _name: &'static str, visitor: V) -> Result<V::Value, CodecError> {
        visitor.visit_unit()
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value, CodecError> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CodecError> {
        let Value::List(items) = self.0 else {
            return Err(CodecError);
        };
        visitor.visit_seq(ListSeqAccess(items.iter()))
    }

    fn deserialize_tuple<V: Visitor<'de>>(self, _len: usize, visitor: V) -> Result<V::Value, CodecError> {
        self.deserialize_seq(visitor)
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _len: usize,
        visitor: V,
    ) -> Result<V::Value, CodecError> {
        self.deserialize_seq(visitor)
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CodecError> {
        let Value::List(items) = self.0 else {
            return Err(CodecError);
        };
        visitor.visit_map(ListMapAccess(items.iter(), None))
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, CodecError> {
        self.deserialize_seq(visitor)
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, CodecError> {
        let Value::List(items) = self.0 else {
            return Err(CodecError);
        };
        let (head, payload) = match items.as_slice() {
            [head] => (head, None),
            [head, payload] => (head, Some(payload)),
            _ => return Err(CodecError),
        };
        visitor.visit_enum(ListEnumAccess { head, payload })
    }

    fn deserialize_identifier<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CodecError> {
        match self.0 {
            Value::Int(idx) => visitor.visit_u64(*idx as u64),
            Value::String(s) => visitor.visit_borrowed_str(s),
            _ => Err(CodecError),
        }
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, CodecError> {
        visitor.visit_unit()
    }
}

struct ListSeqAccess<'de>(std::slice::Iter<'de, Value>);

impl<'de> SeqAccess<'de> for ListSeqAccess<'de> {
    type Error = CodecError;

    fn next_element_seed<T: de::DeserializeSeed<'de>>(&mut self, seed: T) -> Result<Option<T::Value>, CodecError> {
        match self.0.next() {
            Some(next) => seed.deserialize(ValueDeserializer(next)).map(Some),
            None => Ok(None),
        }
    }
}

struct ListMapAccess<'de>(std::slice::Iter<'de, Value>, Option<&'de Value>);

impl<'de> MapAccess<'de> for ListMapAccess<'de> {
    type Error = CodecError;

    fn next_key_seed<K: DeserializeSeed<'de>>(&mut self, seed: K) -> Result<Option<K::Value>, CodecError> {
        let Some(entry) = self.0.next() else {
            return Ok(None);
        };
        let Value::List(pair) = entry else {
            return Err(CodecError);
        };
        let [key, value] = pair.as_slice() else {
            return Err(CodecError);
        };
        self.1 = Some(value);
        seed.deserialize(ValueDeserializer(key)).map(Some)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, CodecError> {
        let value = self.1.take().ok_or(CodecError)?;
        seed.deserialize(ValueDeserializer(value))
    }
}

struct ListEnumAccess<'de> {
    head: &'de Value,
    payload: Option<&'de Value>,
}

impl<'de> EnumAccess<'de> for ListEnumAccess<'de> {
    type Error = CodecError;
    type Variant = ListVariantAccess<'de>;

    fn variant_seed<V: DeserializeSeed<'de>>(self, seed: V) -> Result<(V::Value, Self::Variant), CodecError> {
        let variant = seed.deserialize(ValueDeserializer(self.head))?;
        Ok((variant, ListVariantAccess(self.payload)))
    }
}

struct ListVariantAccess<'de>(Option<&'de Value>);

impl<'de> VariantAccess<'de> for ListVariantAccess<'de> {
    type Error = CodecError;

    fn unit_variant(self) -> Result<(), CodecError> {
        match self.0 {
            None => Ok(()),
            Some(_) => Err(CodecError),
        }
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value, CodecError> {
        let payload = self.0.ok_or(CodecError)?;
        seed.deserialize(ValueDeserializer(payload))
    }

    fn tuple_variant<V: Visitor<'de>>(self, _len: usize, visitor: V) -> Result<V::Value, CodecError> {
        let payload = self.0.ok_or(CodecError)?;
        ValueDeserializer(payload).deserialize_seq(visitor)
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, CodecError> {
        let payload = self.0.ok_or(CodecError)?;
        ValueDeserializer(payload).deserialize_seq(visitor)
    }
}
