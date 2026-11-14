//! Unit enums by member name, with the managed `DataValueReader.ToEnum` rule: a read takes
//! the declared name, its snake_case form, or a declared integer value, and an old member
//! name maps to the member's current one.

use crate::error::TreeError;
use crate::text::{describe, snake_case};
use acacia_binary::Value;
use alloc::format;
use alloc::string::String;

/// A unit enum stored by member name.
pub trait TreeEnum: Copy + 'static {
    /// The managed simple type name errors name: `"TreeDamage"`.
    const TYPE_NAME: &'static str;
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
        .or_else(|| {
            T::MEMBERS
                .iter()
                .find(|member| snake_case(member.0) == name)
        })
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
            by_name(name).ok_or_else(|| {
                TreeError::unknown_enum_name(format!("'{name}' is not a {} member.", T::TYPE_NAME))
            })
        }
        Value::Integer(number) => T::MEMBERS
            .iter()
            .find(|member| member.1 == *number)
            .map(|member| member.2)
            .ok_or_else(|| {
                TreeError::new(format!(
                    "{number} is not a declared {} value.",
                    T::TYPE_NAME
                ))
            }),
        other => Err(TreeError::new(format!(
            "{} expects a member name, its snake_case form, or a declared integer value; found {}.",
            T::TYPE_NAME,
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

            fn read_into<'a>(
                &mut self,
                _: &mut $crate::TreeReader<'a>,
                value: &'a $crate::Value,
            ) -> ::core::result::Result<(), $crate::TreeError> {
                *self = $crate::read_enum(value)?;
                ::core::result::Result::Ok(())
            }

            fn read_new<'a>(
                _: &mut $crate::TreeReader<'a>,
                value: &'a $crate::Value,
            ) -> ::core::result::Result<Self, $crate::TreeError> {
                $crate::read_enum(value)
            }
        }

        impl $crate::TreeSetElement for $type {}

        impl $crate::TreeKey for $type {
            fn encode_key(
                &self,
            ) -> ::core::result::Result<$crate::__private::String, $crate::TreeError> {
                $crate::encode_enum_key(*self)
            }

            fn decode_key(key: &str) -> ::core::result::Result<Self, $crate::TreeError> {
                $crate::decode_enum_key(key)
            }
        }
    };
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{TreeEnum, read_enum};
    use crate::TreeKey;
    use crate::leaves::tests::{read, written};
    use acacia_binary::Value;
    use alloc::string::{String, ToString};

    /// The managed `TreeDamage { Blunt, Fire = 3, Ice }`, with `Ice` once named `Frost`.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub(crate) enum Damage {
        #[default]
        Blunt,
        Fire,
        Ice,
    }

    impl TreeEnum for Damage {
        const TYPE_NAME: &'static str = "TreeDamage";
        const MEMBERS: &'static [(&'static str, i64, Self)] = &[
            ("Blunt", 0, Self::Blunt),
            ("Fire", 3, Self::Fire),
            ("Ice", 4, Self::Ice),
        ];
        const FORMER: &'static [(&'static str, &'static str)] = &[("FrostBite", "Ice")];

        fn name(self) -> &'static str {
            match self {
                Self::Blunt => "Blunt",
                Self::Fire => "Fire",
                Self::Ice => "Ice",
            }
        }
    }

    crate::enum_codec!(Damage);

    fn text(value: &str) -> Value {
        Value::String(String::from(value))
    }

    #[test]
    fn members_read_by_name_snake_case_former_name_or_value() {
        assert_eq!(written(Damage::Ice), Ok(text("Ice")));
        assert_eq!(read::<Damage>(&text("Fire")), Ok(Damage::Fire));
        assert_eq!(read::<Damage>(&text("ice")), Ok(Damage::Ice));
        assert_eq!(read::<Damage>(&text("frost_bite")), Ok(Damage::Ice));
        assert_eq!(read::<Damage>(&Value::Integer(3)), Ok(Damage::Fire));
    }

    #[test]
    fn other_values_fail_with_the_managed_words() {
        let unknown = read_enum::<Damage>(&text("Poison")).expect_err("unknown");
        assert_eq!(unknown.to_string(), "'Poison' is not a TreeDamage member.");
        assert!(unknown.is_unknown_enum_name());
        assert_eq!(
            read::<Damage>(&Value::Integer(1))
                .expect_err("value")
                .to_string(),
            "1 is not a declared TreeDamage value."
        );
        assert_eq!(
            read::<Damage>(&Value::Boolean(true))
                .expect_err("bool")
                .to_string(),
            "TreeDamage expects a member name, its snake_case form, or a declared integer value; found true."
        );
    }

    #[test]
    fn keys_are_member_names() {
        assert_eq!(Damage::Fire.encode_key().as_deref(), Ok("Fire"));
        assert_eq!(Damage::decode_key("blunt"), Ok(Damage::Blunt));
    }
}
