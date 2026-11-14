//! The read half of the bridge: a stored tree handed to a type's own `Deserialize` under
//! the native read rules, with the managed messages and paths. A struct key the type does
//! not read is an unknown key: a Strict read fails on it once the table is read, after any
//! nested table, which is the order the managed reader reports them in.

use crate::error::TreeError;
use crate::reader::{
    LoadMode, array_of, integer_key, narrow_key, string_key, table_of, uint64_key,
};
use crate::text::{describe, snake_case};
use crate::values::{
    expected, integer_in_range, require_array, to_boolean, to_char, to_double, to_i64, to_single,
    to_text,
};
use crate::writer::{index_segment, is_null, key_segment};
use acacia_binary::Value;
use alloc::collections::btree_map;
use alloc::format;
use alloc::string::{String, ToString};
use serde::de::{self, DeserializeSeed, IntoDeserializer, Visitor};
use serde::forward_to_deserialize_any;

/// What one read shares across its values.
pub(super) struct State {
    mode: LoadMode,
    /// Set by the value a type skips with `IgnoredAny`, for its table to note the key.
    ignored: bool,
}

impl State {
    pub(super) fn new(mode: LoadMode) -> Self {
        Self {
            mode,
            ignored: false,
        }
    }
}

/// Reads one stored value.
pub(super) struct TreeDeserializer<'v, 's> {
    pub(super) value: &'v Value,
    pub(super) state: &'s mut State,
}

fn wide_integer() -> TreeError {
    TreeError::new("128-bit integers have no stored form.")
}

/// The variant `text` names, as declared or else in snake_case.
fn member(
    enum_name: &str,
    variants: &[&'static str],
    text: &str,
) -> Result<&'static str, TreeError> {
    variants
        .iter()
        .find(|variant| **variant == text)
        .or_else(|| variants.iter().find(|variant| snake_case(variant) == text))
        .copied()
        .ok_or_else(|| {
            TreeError::unknown_enum_name(format!("'{text}' is not a {enum_name} member."))
        })
}

macro_rules! narrow_integer {
    ($method:ident, $visit:ident, $type:ty, $name:literal) => {
        fn $method<V: Visitor<'v>>(self, visitor: V) -> Result<V::Value, TreeError> {
            let least = i64::from(<$type>::MIN);
            let number = integer_in_range(self.value, least, i64::from(<$type>::MAX), $name)?;
            visitor.$visit(number as $type)
        }
    };
}

impl<'v, 's> TreeDeserializer<'v, 's> {
    fn items(self, count: Option<(usize, &str)>) -> Result<Items<'v, 's>, TreeError> {
        let items = match count {
            Some((count, name)) => require_array(self.value, count, name)?,
            None => array_of(self.value)?,
        };
        Ok(Items {
            items: items.iter(),
            index: 0,
            state: self.state,
        })
    }

    fn entries(self, fields: bool) -> Result<Entries<'v, 's>, TreeError> {
        Ok(Entries {
            entries: table_of(self.value)?.iter(),
            current: None,
            unknown: None,
            fields,
            state: self.state,
        })
    }
}

impl<'v> de::Deserializer<'v> for TreeDeserializer<'v, '_> {
    type Error = TreeError;

    fn is_human_readable(&self) -> bool {
        true
    }

    fn deserialize_any<V: Visitor<'v>>(self, visitor: V) -> Result<V::Value, TreeError> {
        match self.value {
            Value::Integer(number) => visitor.visit_i64(*number),
            Value::Float(number) => visitor.visit_f64(*number),
            Value::String(text) | Value::Datetime(text) => visitor.visit_str(text),
            Value::Boolean(flag) => visitor.visit_bool(*flag),
            Value::Array(_) => visitor.visit_seq(self.items(None)?),
            Value::Table(_) if is_null(self.value) => visitor.visit_unit(),
            Value::Table(_) => visitor.visit_map(self.entries(false)?),
        }
    }

    fn deserialize_bool<V: Visitor<'v>>(self, visitor: V) -> Result<V::Value, TreeError> {
        visitor.visit_bool(to_boolean(self.value)?)
    }

    narrow_integer!(deserialize_i8, visit_i8, i8, "SByte");
    narrow_integer!(deserialize_i16, visit_i16, i16, "Int16");
    narrow_integer!(deserialize_i32, visit_i32, i32, "Int32");
    narrow_integer!(deserialize_u8, visit_u8, u8, "Byte");
    narrow_integer!(deserialize_u16, visit_u16, u16, "UInt16");
    narrow_integer!(deserialize_u32, visit_u32, u32, "UInt32");

    fn deserialize_i64<V: Visitor<'v>>(self, visitor: V) -> Result<V::Value, TreeError> {
        visitor.visit_i64(to_i64(self.value)?)
    }

    /// The managed `ulong` keeps its bit pattern.
    fn deserialize_u64<V: Visitor<'v>>(self, visitor: V) -> Result<V::Value, TreeError> {
        visitor.visit_u64(to_i64(self.value)? as u64)
    }

    fn deserialize_i128<V: Visitor<'v>>(self, _: V) -> Result<V::Value, TreeError> {
        Err(wide_integer())
    }

    fn deserialize_u128<V: Visitor<'v>>(self, _: V) -> Result<V::Value, TreeError> {
        Err(wide_integer())
    }

    fn deserialize_f32<V: Visitor<'v>>(self, visitor: V) -> Result<V::Value, TreeError> {
        visitor.visit_f32(to_single(self.value)?)
    }

    fn deserialize_f64<V: Visitor<'v>>(self, visitor: V) -> Result<V::Value, TreeError> {
        visitor.visit_f64(to_double(self.value)?)
    }

    fn deserialize_char<V: Visitor<'v>>(self, visitor: V) -> Result<V::Value, TreeError> {
        visitor.visit_char(to_char(self.value)?)
    }

    fn deserialize_str<V: Visitor<'v>>(self, visitor: V) -> Result<V::Value, TreeError> {
        visitor.visit_string(to_text(self.value)?)
    }

    fn deserialize_string<V: Visitor<'v>>(self, visitor: V) -> Result<V::Value, TreeError> {
        self.deserialize_str(visitor)
    }

    /// Bytes are stored as an array of `Byte` integers.
    fn deserialize_bytes<V: Visitor<'v>>(self, visitor: V) -> Result<V::Value, TreeError> {
        self.deserialize_seq(visitor)
    }

    fn deserialize_byte_buf<V: Visitor<'v>>(self, visitor: V) -> Result<V::Value, TreeError> {
        self.deserialize_seq(visitor)
    }

    fn deserialize_option<V: Visitor<'v>>(self, visitor: V) -> Result<V::Value, TreeError> {
        if is_null(self.value) {
            visitor.visit_none()
        } else {
            visitor.visit_some(self)
        }
    }

    fn deserialize_unit<V: Visitor<'v>>(self, visitor: V) -> Result<V::Value, TreeError> {
        if is_null(self.value) {
            visitor.visit_unit()
        } else {
            Err(expected("null", self.value))
        }
    }

    fn deserialize_unit_struct<V: Visitor<'v>>(
        self,
        _: &'static str,
        visitor: V,
    ) -> Result<V::Value, TreeError> {
        self.deserialize_unit(visitor)
    }

    fn deserialize_newtype_struct<V: Visitor<'v>>(
        self,
        _: &'static str,
        visitor: V,
    ) -> Result<V::Value, TreeError> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_seq<V: Visitor<'v>>(self, visitor: V) -> Result<V::Value, TreeError> {
        visitor.visit_seq(self.items(None)?)
    }

    fn deserialize_tuple<V: Visitor<'v>>(
        self,
        length: usize,
        visitor: V,
    ) -> Result<V::Value, TreeError> {
        visitor.visit_seq(self.items(Some((length, "Tuple")))?)
    }

    fn deserialize_tuple_struct<V: Visitor<'v>>(
        self,
        name: &'static str,
        length: usize,
        visitor: V,
    ) -> Result<V::Value, TreeError> {
        visitor.visit_seq(self.items(Some((length, name)))?)
    }

    fn deserialize_map<V: Visitor<'v>>(self, visitor: V) -> Result<V::Value, TreeError> {
        visitor.visit_map(self.entries(false)?)
    }

    fn deserialize_struct<V: Visitor<'v>>(
        self,
        _: &'static str,
        _: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, TreeError> {
        visitor.visit_map(self.entries(true)?)
    }

    /// A unit variant by name, its snake_case form or its index; a data-carrying variant
    /// as `{"Variant": payload}`.
    fn deserialize_enum<V: Visitor<'v>>(
        self,
        name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, TreeError> {
        let (variant, payload) = match self.value {
            Value::String(text) => (member(name, variants, text)?, None),
            Value::Integer(number) => {
                let variant = usize::try_from(*number)
                    .ok()
                    .and_then(|index| variants.get(index))
                    .ok_or_else(|| {
                        TreeError::new(format!("{number} is not a declared {name} value."))
                    })?;
                (*variant, None)
            }
            Value::Table(table) if table.len() == 1 && !is_null(self.value) => {
                let (key, payload) = table
                    .iter()
                    .next()
                    .ok_or_else(|| expected("a table", self.value))?;
                (member(name, variants, key)?, Some(payload))
            }
            other => {
                return Err(TreeError::new(format!(
                    "{name} expects a member name, its snake_case form, or a declared integer value; found {}.",
                    describe(other)
                )));
            }
        };
        visitor.visit_enum(Variant {
            name: variant,
            payload,
            state: self.state,
        })
    }

    fn deserialize_identifier<V: Visitor<'v>>(self, visitor: V) -> Result<V::Value, TreeError> {
        self.deserialize_str(visitor)
    }

    fn deserialize_ignored_any<V: Visitor<'v>>(self, visitor: V) -> Result<V::Value, TreeError> {
        self.state.ignored = true;
        visitor.visit_unit()
    }
}

/// The elements of an array.
struct Items<'v, 's> {
    items: core::slice::Iter<'v, Value>,
    index: usize,
    state: &'s mut State,
}

impl<'v> de::SeqAccess<'v> for Items<'v, '_> {
    type Error = TreeError;

    fn next_element_seed<S: DeserializeSeed<'v>>(
        &mut self,
        seed: S,
    ) -> Result<Option<S::Value>, TreeError> {
        let Some(value) = self.items.next() else {
            return Ok(None);
        };
        let index = self.index;
        self.index += 1;
        seed.deserialize(TreeDeserializer {
            value,
            state: &mut *self.state,
        })
        .map(Some)
        .map_err(|error| error.at(&index_segment(index), false))
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.items.len())
    }
}

/// The entries of a table: a struct's fields, keys as they are, or a map's entries, keys
/// decoded by the native dictionary key rules.
struct Entries<'v, 's> {
    entries: btree_map::Iter<'v, String, Value>,
    current: Option<(&'v str, &'v Value)>,
    unknown: Option<&'v str>,
    fields: bool,
    state: &'s mut State,
}

impl<'v> de::MapAccess<'v> for Entries<'v, '_> {
    type Error = TreeError;

    fn next_key_seed<S: DeserializeSeed<'v>>(
        &mut self,
        seed: S,
    ) -> Result<Option<S::Value>, TreeError> {
        let Some((key, value)) = self.entries.next() else {
            return match self.unknown {
                Some(key) if self.state.mode == LoadMode::Strict => {
                    Err(TreeError::at_path(key, "unknown key."))
                }
                _ => Ok(None),
            };
        };
        self.current = Some((key, value));
        if self.fields {
            seed.deserialize(IntoDeserializer::<TreeError>::into_deserializer(
                key.as_str(),
            ))
            .map(Some)
        } else {
            seed.deserialize(KeyDeserializer { key })
                .map(Some)
                .map_err(|error| error.at(&key_segment(key), false))
        }
    }

    fn next_value_seed<S: DeserializeSeed<'v>>(&mut self, seed: S) -> Result<S::Value, TreeError> {
        let (key, value) = self
            .current
            .take()
            .ok_or_else(|| TreeError::new("a map value was read before its key."))?;
        self.state.ignored = false;
        let read = seed.deserialize(TreeDeserializer {
            value,
            state: &mut *self.state,
        });
        let read = match self.fields {
            true => read.map_err(|error| error.at(key, true)),
            false => read.map_err(|error| error.at(&key_segment(key), false)),
        }?;
        if core::mem::take(&mut self.state.ignored) && self.fields && self.unknown.is_none() {
            self.unknown = Some(key);
        }
        Ok(read)
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.entries.len())
    }
}

/// An enum variant and the payload a data-carrying variant stores.
struct Variant<'v, 's> {
    name: &'static str,
    payload: Option<&'v Value>,
    state: &'s mut State,
}

impl<'v, 's> Variant<'v, 's> {
    fn payload(self) -> Result<TreeDeserializer<'v, 's>, TreeError> {
        let value = self.payload.ok_or_else(|| {
            TreeError::new(format!(
                "Variant '{}' holds a value, stored as {{\"{}\": value}}.",
                self.name, self.name
            ))
        })?;
        Ok(TreeDeserializer {
            value,
            state: self.state,
        })
    }
}

impl<'v, 's> de::EnumAccess<'v> for Variant<'v, 's> {
    type Error = TreeError;
    type Variant = Self;

    fn variant_seed<S: DeserializeSeed<'v>>(self, seed: S) -> Result<(S::Value, Self), TreeError> {
        let variant =
            seed.deserialize(IntoDeserializer::<TreeError>::into_deserializer(self.name))?;
        Ok((variant, self))
    }
}

impl<'v> de::VariantAccess<'v> for Variant<'v, '_> {
    type Error = TreeError;

    fn unit_variant(self) -> Result<(), TreeError> {
        match self.payload {
            Some(value) if !is_null(value) => Err(expected("null", value).at(self.name, false)),
            _ => Ok(()),
        }
    }

    fn newtype_variant_seed<S: DeserializeSeed<'v>>(self, seed: S) -> Result<S::Value, TreeError> {
        let name = self.name;
        seed.deserialize(self.payload()?)
            .map_err(|error| error.at(name, false))
    }

    fn tuple_variant<V: Visitor<'v>>(
        self,
        length: usize,
        visitor: V,
    ) -> Result<V::Value, TreeError> {
        let name = self.name;
        de::Deserializer::deserialize_tuple_struct(self.payload()?, name, length, visitor)
            .map_err(|error| error.at(name, false))
    }

    fn struct_variant<V: Visitor<'v>>(
        self,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, TreeError> {
        let name = self.name;
        de::Deserializer::deserialize_struct(self.payload()?, name, fields, visitor)
            .map_err(|error| error.at(name, false))
    }
}

/// A stored map key, read by the native dictionary key rules.
struct KeyDeserializer<'v> {
    key: &'v str,
}

macro_rules! narrow_key {
    ($method:ident, $visit:ident) => {
        fn $method<V: Visitor<'v>>(self, visitor: V) -> Result<V::Value, TreeError> {
            visitor.$visit(narrow_key(self.key)?)
        }
    };
}

impl<'v> de::Deserializer<'v> for KeyDeserializer<'v> {
    type Error = TreeError;

    fn deserialize_any<V: Visitor<'v>>(self, visitor: V) -> Result<V::Value, TreeError> {
        visitor.visit_string(string_key(self.key)?)
    }

    narrow_key!(deserialize_i8, visit_i8);
    narrow_key!(deserialize_i16, visit_i16);
    narrow_key!(deserialize_i32, visit_i32);
    narrow_key!(deserialize_u8, visit_u8);
    narrow_key!(deserialize_u16, visit_u16);
    narrow_key!(deserialize_u32, visit_u32);

    fn deserialize_i64<V: Visitor<'v>>(self, visitor: V) -> Result<V::Value, TreeError> {
        visitor.visit_i64(integer_key(self.key)?)
    }

    fn deserialize_u64<V: Visitor<'v>>(self, visitor: V) -> Result<V::Value, TreeError> {
        visitor.visit_u64(uint64_key(self.key)?)
    }

    fn deserialize_char<V: Visitor<'v>>(self, visitor: V) -> Result<V::Value, TreeError> {
        let text = string_key(self.key)?;
        let mut chars = text.chars();
        match (chars.next(), chars.next()) {
            (Some(character), None) if u32::from(character) <= 0xFFFF => {
                visitor.visit_char(character)
            }
            _ => Err(expected(
                "a single character",
                &Value::String(text.to_string()),
            )),
        }
    }

    fn deserialize_option<V: Visitor<'v>>(self, visitor: V) -> Result<V::Value, TreeError> {
        visitor.visit_some(self)
    }

    fn deserialize_newtype_struct<V: Visitor<'v>>(
        self,
        _: &'static str,
        visitor: V,
    ) -> Result<V::Value, TreeError> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_enum<V: Visitor<'v>>(
        self,
        name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, TreeError> {
        let variant = member(name, variants, self.key)?;
        visitor.visit_enum(IntoDeserializer::<TreeError>::into_deserializer(variant))
    }

    forward_to_deserialize_any! {
        <W: Visitor<'v>>
        bool i128 u128 f32 f64 str string bytes byte_buf unit unit_struct seq tuple
        tuple_struct map struct identifier ignored_any
    }
}
