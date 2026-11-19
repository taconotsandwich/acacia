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
