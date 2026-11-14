//! The enum rule every authored-value reader applies, the C# data reader
//! included: a variant is written as its declared name, that name in
//! snake_case, or the integer value of a declared variant. Anything else is an
//! error.

use std::fmt;

use serde::de::{Deserializer, Error, Visitor};

#[cfg(feature = "acacia-animation2d")]
use acacia_animation2d::PlaybackDirection;
#[cfg(feature = "acacia-animation3d")]
use acacia_animation3d::{InterpolationMode, clip::LoopMode};

#[cfg(feature = "acacia-animation2d")]
pub(super) fn playback_direction<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<PlaybackDirection, D::Error> {
    use PlaybackDirection::{Forward, PingPong, PingPongReverse, Reverse};
    deserialize(
        deserializer,
        "PlaybackDirection",
        &[
            ("Forward", Forward as i64, Forward),
            ("PingPong", PingPong as i64, PingPong),
            ("Reverse", Reverse as i64, Reverse),
            ("PingPongReverse", PingPongReverse as i64, PingPongReverse),
        ],
    )
}

#[cfg(feature = "acacia-animation3d")]
pub(super) fn loop_mode<'de, D: Deserializer<'de>>(deserializer: D) -> Result<LoopMode, D::Error> {
    use LoopMode::{Loop, Once, PingPong};
    deserialize(
        deserializer,
        "LoopMode",
        &[
            ("Once", Once as i64, Once),
            ("Loop", Loop as i64, Loop),
            ("PingPong", PingPong as i64, PingPong),
        ],
    )
}

#[cfg(feature = "acacia-animation3d")]
pub(super) fn interpolation_mode<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<InterpolationMode, D::Error> {
    use InterpolationMode::{CubicSpline, Linear, Step};
    deserialize(
        deserializer,
        "InterpolationMode",
        &[
            ("Step", Step as i64, Step),
            ("Linear", Linear as i64, Linear),
            ("CubicSpline", CubicSpline as i64, CubicSpline),
        ],
    )
}

/// One declared variant: its name, its integer value and the variant.
type Variant<T> = (&'static str, i64, T);

fn deserialize<'de, D: Deserializer<'de>, T: Copy>(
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
        // A declared name wins over another variant's snake_case form.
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

/// `PingPong` is `ping_pong`: an underscore before every upper-case letter
/// after the first, then lower case; the C# reader spells it the same way.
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
#[path = "../tests/acaciadata_importer/authored_enum.rs"]
mod tests;
