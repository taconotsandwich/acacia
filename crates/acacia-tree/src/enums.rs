//! Unit enums by member name, with the managed `DataValueReader.ToEnum` rule: a read takes
//! the declared name, its snake_case form, or a declared integer value, and an old member
//! name maps to the member's current one.

use crate::codec::{last_segment, simple_name};
use crate::error::TreeError;
use crate::text::{describe, snake_case};
use acacia_binary::Value;
use alloc::format;
use alloc::string::String;

/// A unit enum stored by member name.
pub trait TreeEnum: Copy + 'static {
    /// The canonical type name, by the rule of [`crate::TreeObject::NAME`].
    const NAME: &'static str;
    /// The type's own name, without namespace or crate, which errors name: `"TreeDamage"`.
    const SIMPLE_NAME: &'static str = last_segment(simple_name(Self::NAME), b':');
    /// Every member in declaration order: stored name, integer value, member.
    const MEMBERS: &'static [(&'static str, i64, Self)];
    /// Each old member name with the member's current name.
    const FORMER: &'static [(&'static str, &'static str)] = &[];

    /// The stored name of this member.
    fn name(self) -> &'static str;
}

/// The member a name spells, as declared or else in snake_case; a declared name wins over
/// another member's snake_case form.
fn by_name<T: TreeEnum>(name: &str) -> Option<T> {
    T::MEMBERS
        .iter()
        .find(|member| member.0 == name)
        .or_else(|| T::MEMBERS.iter().find(|member| snake_case(member.0) == name))
        .map(|member| member.2)
}

/// The current name for `name`: itself when it names a member, else the current name of
/// the first old name it spells, else itself.
fn current_member<T: TreeEnum>(name: &str) -> &str {
    if by_name::<T>(name).is_some() {
        return name;
    }
    T::FORMER
        .iter()
        .find(|(old, _)| name == *old || name == snake_case(old))
        .map_or(name, |(_, current)| current)
}

/// The stored form of a member.
pub fn write_enum<T: TreeEnum>(value: T) -> Result<Value, TreeError> {
    Ok(Value::String(String::from(value.name())))
}

/// A member read from its name, its snake_case form, an old name, or a declared integer.
/// A name that is not a member fails as an unknown name, which an upgradable field skips.
pub fn read_enum<T: TreeEnum>(value: &Value) -> Result<T, TreeError> {
    match value {
        Value::String(name) => {
            let name = current_member::<T>(name);
            by_name(name)
                .ok_or_else(|| TreeError::unknown_enum_name(format!("'{name}' is not a {} member.", T::SIMPLE_NAME)))
        }
        Value::Integer(number) => T::MEMBERS
            .iter()
            .find(|member| member.1 == *number)
            .map(|member| member.2)
            .ok_or_else(|| TreeError::new(format!("{number} is not a declared {} value.", T::SIMPLE_NAME))),
        other => Err(TreeError::new(format!(
            "{} expects a member name, its snake_case form, or a declared integer value; found {}.",
            T::SIMPLE_NAME,
            describe(other)
        ))),
    }
}

/// A dictionary key of a member: its name.
pub fn encode_enum_key<T: TreeEnum>(value: T) -> Result<String, TreeError> {
    Ok(String::from(value.name()))
}

/// A member from a dictionary key, by the [`read_enum`] name rule.
pub fn decode_enum_key<T: TreeEnum>(key: &str) -> Result<T, TreeError> {
    read_enum(&Value::String(String::from(key)))
}

/// Implements [`crate::TreeCodec`], [`crate::TreeSetElement`] and [`crate::TreeKey`] for a
/// [`TreeEnum`].
#[macro_export]
macro_rules! enum_codec {
    ($type:ty) => {
        impl $crate::TreeCodec for $type {
            fn write(
                &mut self,
                _: &mut $crate::TreeWriter,
            ) -> ::core::result::Result<$crate::Value, $crate::TreeError> {
                $crate::write_enum(*self)
            }

            fn read_into(
                &mut self,
                _: &mut $crate::TreeReader,
                value: &$crate::Value,
            ) -> ::core::result::Result<(), $crate::TreeError> {
                *self = $crate::read_enum(value)?;
                ::core::result::Result::Ok(())
            }

            fn read_new(
                _: &mut $crate::TreeReader,
                value: &$crate::Value,
            ) -> ::core::result::Result<Self, $crate::TreeError> {
                $crate::read_enum(value)
            }
        }

        impl $crate::TreeSetElement for $type {}

        impl $crate::TreeKey for $type {
            fn encode_key(&self) -> ::core::result::Result<$crate::__private::String, $crate::TreeError> {
                $crate::encode_enum_key(*self)
            }

            fn decode_key(key: &str) -> ::core::result::Result<Self, $crate::TreeError> {
                $crate::decode_enum_key(key)
            }
        }
    };
}

#[cfg(test)]
#[path = "tests/enums.rs"]
pub(crate) mod tests;
