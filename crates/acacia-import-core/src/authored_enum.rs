//! The enum rule every authored-value reader applies, the C# data reader
//! included: a variant is written as its declared name, that name in
//! snake_case, or the integer value of a declared variant. Anything else is an
//! error.

use std::fmt;

use serde::de::{Deserializer, Error, Visitor};

/// One declared variant: its name, its integer value and the variant.
pub type Variant<T> = (&'static str, i64, T);

pub fn deserialize<'de, D: Deserializer<'de>, T: Copy>(
    deserializer: D,
    type_name: &'static str,
    variants: &[Variant<T>],
) -> Result<T, D::Error> {
    deserializer.deserialize_any(EnumVisitor {
        type_name,
        variants,
    })
}

struct EnumVisitor<'a, T> {
    type_name: &'static str,
    variants: &'a [Variant<T>],
}

impl<'de, T: Copy> Visitor<'de> for EnumVisitor<'_, T> {
    type Value = T;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "a {} variant name, its snake_case form, or a declared integer value",
            self.type_name
        )
    }

    fn visit_str<E: Error>(self, text: &str) -> Result<T, E> {
        self.variants
            .iter()
            .find(|(name, _, _)| *name == text)
            .or_else(|| {
                self.variants
                    .iter()
                    .find(|(name, _, _)| snake_case(name) == text)
            })
            .map(|(_, _, variant)| *variant)
            .ok_or_else(|| E::custom(format!("'{text}' is not a {} variant", self.type_name)))
    }

    fn visit_i64<E: Error>(self, number: i64) -> Result<T, E> {
        self.variants
            .iter()
            .find(|(_, value, _)| *value == number)
            .map(|(_, _, variant)| *variant)
            .ok_or_else(|| {
                E::custom(format!(
                    "{number} is not a declared {} value",
                    self.type_name
                ))
            })
    }

    fn visit_u64<E: Error>(self, number: u64) -> Result<T, E> {
        match i64::try_from(number) {
            Ok(number) => self.visit_i64(number),
            Err(_) => Err(E::custom(format!(
                "{number} is not a declared {} value",
                self.type_name
            ))),
        }
    }
}

fn snake_case(name: &str) -> String {
    let mut snake = String::with_capacity(name.len() + 4);
    for (index, character) in name.chars().enumerate() {
        if index > 0 && character.is_uppercase() {
            snake.push('_');
        }
        snake.extend(character.to_lowercase());
    }
    snake
}

#[cfg(test)]
#[path = "tests/authored_enum.rs"]
mod tests;
