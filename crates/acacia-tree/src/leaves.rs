//! The scalar and engine leaves, with the managed `TreeWriter.Of` encodings: integers are
//! i64 (a `u64` keeps its bit pattern), floats finite doubles, a `char` one UTF-16 unit,
//! a GUID its hyphenated text, an entity its raw bits, an asset reference its id or `""`.

use crate::codec::{TreeCodec, TreeKey};
use crate::error::TreeError;
use crate::reader::{TreeReader, integer_key, narrow_key, string_key, uint64_key};
use crate::values::{
    double_value, integer_in_range, single_value, to_asset_id, to_boolean, to_char, to_double, to_i64, to_single,
    to_text, to_uuid,
};
use crate::writer::{TreeWriter, is_null, key_of, null};
use acacia_binary::Value;
use acacia_core::engine::EntityBits;
use acacia_core::{Asset, AssetRef, Entity};
use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use uuid::Uuid;

/// Implements [`TreeCodec`] for a leaf from its write and read expressions; a leaf read
/// replaces the value whole.
macro_rules! leaf_codec {
    ($type:ty, |$value:ident| $write:expr, |$tree:ident| $read:expr) => {
        impl $crate::codec::TreeCodec for $type {
            fn write(
                &mut self,
                _: &mut $crate::writer::TreeWriter,
            ) -> Result<acacia_binary::Value, $crate::error::TreeError> {
                let $value: &Self = self;
                $write
            }

            fn read_into(
                &mut self,
                reader: &mut $crate::reader::TreeReader,
                value: &acacia_binary::Value,
            ) -> Result<(), $crate::error::TreeError> {
                *self = <Self as $crate::codec::TreeCodec>::read_new(reader, value)?;
                Ok(())
            }

            fn read_new(
                _: &mut $crate::reader::TreeReader,
                $tree: &acacia_binary::Value,
            ) -> Result<Self, $crate::error::TreeError> {
                $read
            }
        }
    };
}

pub(crate) use leaf_codec;

leaf_codec!(bool, |value| Ok(Value::Boolean(*value)), |tree| to_boolean(tree));

macro_rules! narrow_integers {
    ($($type:ty => $name:literal),* $(,)?) => {$(
        leaf_codec!(
            $type,
            |value| Ok(Value::Integer(i64::from(*value))),
            |tree| integer_in_range(tree, i64::from(<$type>::MIN), i64::from(<$type>::MAX), $name)
                .map(|number| number as $type)
        );

        impl TreeKey for $type {
            fn encode_key(&self) -> Result<String, TreeError> {
                Ok(self.to_string())
            }

            fn decode_key(key: &str) -> Result<Self, TreeError> {
                narrow_key(key)
            }
        }
    )*};
}

narrow_integers!(
    i8 => "SByte",
    u8 => "Byte",
    i16 => "Int16",
    u16 => "UInt16",
    i32 => "Int32",
    u32 => "UInt32",
);

leaf_codec!(i64, |value| Ok(Value::Integer(*value)), |tree| to_i64(tree));

impl TreeKey for i64 {
    fn encode_key(&self) -> Result<String, TreeError> {
        Ok(self.to_string())
    }

    fn decode_key(key: &str) -> Result<Self, TreeError> {
        integer_key(key)
    }
}

leaf_codec!(u64, |value| Ok(Value::Integer(*value as i64)), |tree| {
    to_i64(tree).map(|bits| bits as u64)
});

impl TreeKey for u64 {
    fn encode_key(&self) -> Result<String, TreeError> {
        Ok(self.to_string())
    }

    fn decode_key(key: &str) -> Result<Self, TreeError> {
        uint64_key(key)
    }
}

leaf_codec!(f32, |value| single_value(*value), |tree| to_single(tree));

leaf_codec!(f64, |value| double_value(*value), |tree| to_double(tree));

leaf_codec!(char, |value| char_value(*value), |tree| to_char(tree));

/// A managed `char` holds one UTF-16 unit, so a character past U+FFFF has no stored form.
pub(crate) fn char_value(value: char) -> Result<Value, TreeError> {
    let code = u32::from(value);
    if code > 0xFFFF {
        return Err(TreeError::new(format!(
            "U+{code:04X} needs two UTF-16 units, but a char holds one."
        )));
    }
    Ok(Value::String(value.to_string()))
}

leaf_codec!(String, |value| Ok(Value::String(value.clone())), |tree| {
    to_text(tree)
});

impl TreeKey for String {
    fn encode_key(&self) -> Result<String, TreeError> {
        Ok(key_of(self))
    }

    fn decode_key(key: &str) -> Result<Self, TreeError> {
        string_key(key)
    }
}

leaf_codec!(Uuid, |value| Ok(Value::String(value.to_string())), |tree| {
    to_uuid(tree)
});

leaf_codec!(
    Entity,
    |value| {
        let bits = (u64::from(value.generation()) << 32) | u64::from(value.index());
        Ok(Value::Integer(bits as i64))
    },
    |tree| {
        let bits = to_i64(tree)? as u64;
        Ok(Entity::new(bits as u32, (bits >> 32) as u32))
    }
);

impl<T: Resource> TreeCodec for AssetRef<T> {
    fn write(&mut self, _: &mut TreeWriter) -> Result<Value, TreeError> {
        Ok(Value::String(if self.is_nil() {
            String::new()
        } else {
            self.id().value().to_string()
        }))
    }

    fn read_into(&mut self, reader: &mut TreeReader, value: &Value) -> Result<(), TreeError> {
        *self = Self::read_new(reader, value)?;
        Ok(())
    }

    fn read_new(_: &mut TreeReader, value: &Value) -> Result<Self, TreeError> {
        Ok(to_asset_id(value)?.map_or_else(Self::nil, Self::from_uuid))
    }
}

/// A nullable value: `None` is `{"$null": true}`. A present value reads the stored value
/// into itself, so a present object keeps the fields the tree does not name.
impl<T: TreeCodec> TreeCodec for Option<T> {
    fn write(&mut self, writer: &mut TreeWriter) -> Result<Value, TreeError> {
        match self {
            Some(value) => value.write(writer),
            None => Ok(null()),
        }
    }

    fn read_into(&mut self, reader: &mut TreeReader, value: &Value) -> Result<(), TreeError> {
        if is_null(value) {
            *self = None;
            return Ok(());
        }
        match self {
            Some(current) => current.read_into(reader, value),
            None => {
                *self = Some(T::read_new(reader, value)?);
                Ok(())
            }
        }
    }

    fn read_new(reader: &mut TreeReader, value: &Value) -> Result<Self, TreeError> {
        if is_null(value) {
            Ok(None)
        } else {
            T::read_new(reader, value).map(Some)
        }
    }
}

/// A boxed value is the value: boxing only lets a type hold itself.
impl<T: TreeCodec> TreeCodec for Box<T> {
    fn write(&mut self, writer: &mut TreeWriter) -> Result<Value, TreeError> {
        self.as_mut().write(writer)
    }

    fn read_into(&mut self, reader: &mut TreeReader, value: &Value) -> Result<(), TreeError> {
        self.as_mut().read_into(reader, value)
    }

    fn read_new(reader: &mut TreeReader, value: &Value) -> Result<Self, TreeError> {
        T::read_new(reader, value).map(Box::new)
    }
}

#[cfg(test)]
#[path = "tests/leaves.rs"]
pub(crate) mod tests;
