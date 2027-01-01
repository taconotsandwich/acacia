//! The stored form of a joint's values in a node file, for the serde
//! attributes of [`Joint`](crate::Joint) and each dimension's joint kind.
//!
//! A value the solver cannot use, such as an axis without a direction, is
//! refused when the node loads, by the rules a script's write follows.

use serde::de::Error;
use serde::{Deserialize, Deserializer};

use crate::math::PhysicsVector;

/// The separation a stored distance or spring joint keeps when it names none.
pub const DEFAULT_DISTANCE: f32 = 1.0;
/// The stiffness of a stored spring joint that names none.
pub const DEFAULT_SPRING_STIFFNESS: f32 = 100.0;
/// The damping of a stored spring joint that names none.
pub const DEFAULT_SPRING_DAMPING: f32 = 10.0;

pub const fn default_distance() -> f32 {
    DEFAULT_DISTANCE
}

pub const fn default_spring_stiffness() -> f32 {
    DEFAULT_SPRING_STIFFNESS
}

pub const fn default_spring_damping() -> f32 {
    DEFAULT_SPRING_DAMPING
}

/// Write a joined body as the blank node id. A node id needs the world it
/// names a node of, so the dimension crate's descriptor writes the real one.
pub(crate) fn serialize_body<S: serde::Serializer>(_: &acacia_core::Entity, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.serialize_str("")
}

/// A joint's kind and the kind's values, which are what is left of its table.
/// A joint that names no kind and no kind's value has the default kind; one
/// that gives values without a kind is refused, since nothing says whose they
/// are.
pub(crate) fn kind<'de, J, D>(deserializer: D) -> Result<J, D::Error>
where
    J: Deserialize<'de> + Default,
    D: Deserializer<'de>,
{
    let values = acacia_binary::Table::deserialize(deserializer)?;
    if values.is_empty() {
        return Ok(J::default());
    }
    J::deserialize(acacia_binary::Value::Table(values)).map_err(D::Error::custom)
}

/// A direction: finite and longer than nothing.
pub fn axis<'de, V, D>(deserializer: D) -> Result<V, D::Error>
where
    V: PhysicsVector + Deserialize<'de>,
    D: Deserializer<'de>,
{
    let axis = V::deserialize(deserializer)?;
    if !axis.is_finite() || axis == V::ZERO {
        return Err(D::Error::custom("a joint axis must be finite and not zero"));
    }
    Ok(axis)
}

/// A point in a body's local space.
pub(crate) fn anchor<'de, V, D>(deserializer: D) -> Result<V, D::Error>
where
    V: PhysicsVector + Deserialize<'de>,
    D: Deserializer<'de>,
{
    let anchor = V::deserialize(deserializer)?;
    if !anchor.is_finite() {
        return Err(D::Error::custom("a joint anchor must be finite"));
    }
    Ok(anchor)
}

pub(crate) fn finite<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f32, D::Error> {
    let value = f32::deserialize(deserializer)?;
    if !value.is_finite() {
        return Err(D::Error::custom("a joint value must be finite"));
    }
    Ok(value)
}

/// A distance, stiffness, damping or force.
pub fn non_negative<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f32, D::Error> {
    let value = f32::deserialize(deserializer)?;
    if !value.is_finite() || value < 0.0 {
        return Err(D::Error::custom(
            "a joint distance, stiffness, damping or force must be finite and not negative",
        ));
    }
    Ok(value)
}

/// As [`non_negative`], for a limit a joint may go without.
pub fn optional_non_negative<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<f32>, D::Error> {
    non_negative(deserializer).map(Some)
}

/// A joint's optional `(min, max)` pair, stored as a table of `min` and `max`.
pub mod limits {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    #[derive(Default, Serialize, Deserialize)]
    #[serde(default)]
    struct StoredLimits {
        #[serde(deserialize_with = "super::finite")]
        min: f32,
        #[serde(deserialize_with = "super::finite")]
        max: f32,
    }

    pub fn serialize<S: Serializer>(limits: &Option<(f32, f32)>, serializer: S) -> Result<S::Ok, S::Error> {
        limits.map(|(min, max)| StoredLimits { min, max }).serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<(f32, f32)>, D::Error> {
        let limits = Option::<StoredLimits>::deserialize(deserializer)?;
        Ok(limits.map(|limits| (limits.min, limits.max)))
    }
}
