use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;
use core::ops::{Index, IndexMut};

use serde::de::DeserializeOwned;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

mod de;
#[cfg(any(feature = "authoring", test))]
mod ser;

pub type Table = BTreeMap<String, Value>;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    String(String),
    Integer(i64),
    Float(f64),
    Boolean(bool),
    Datetime(String),
    Array(Vec<Value>),
    Table(Table),
}

impl fmt::Display for Value {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::String(value) => write!(formatter, "{value:?}"),
            Self::Integer(value) => value.fmt(formatter),
            Self::Float(value) => value.fmt(formatter),
            Self::Boolean(value) => value.fmt(formatter),
            Self::Datetime(value) => formatter.write_str(value),
            Self::Array(values) => {
                formatter.write_str("[")?;
                for (index, value) in values.iter().enumerate() {
                    if index != 0 {
                        formatter.write_str(", ")?;
                    }
                    value.fmt(formatter)?;
                }
                formatter.write_str("]")
            }
            Self::Table(values) => {
                formatter.write_str("{ ")?;
                for (index, (key, value)) in values.iter().enumerate() {
                    if index != 0 {
                        formatter.write_str(", ")?;
                    }
                    write!(formatter, "{key} = {value}")?;
                }
                formatter.write_str(" }")
            }
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ValueError(String);

impl ValueError {
    pub(crate) fn message(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl serde::de::Error for ValueError {
    fn custom<T>(message: T) -> Self
    where
        T: fmt::Display,
    {
        Self::message(message.to_string())
    }
}

#[cfg(any(feature = "authoring", test))]
impl serde::ser::Error for ValueError {
    fn custom<T>(message: T) -> Self
    where
        T: fmt::Display,
    {
        Self::message(message.to_string())
    }
}

impl Value {
    #[must_use]
    pub const fn is_str(&self) -> bool {
        matches!(self, Self::String(_))
    }

    #[must_use]
    pub const fn is_integer(&self) -> bool {
        matches!(self, Self::Integer(_))
    }

    #[must_use]
    pub const fn is_float(&self) -> bool {
        matches!(self, Self::Float(_))
    }

    #[must_use]
    pub const fn is_bool(&self) -> bool {
        matches!(self, Self::Boolean(_))
    }

    #[must_use]
    pub const fn is_datetime(&self) -> bool {
        matches!(self, Self::Datetime(_))
    }

    #[must_use]
    pub const fn is_array(&self) -> bool {
        matches!(self, Self::Array(_))
    }

    #[must_use]
    pub const fn is_table(&self) -> bool {
        matches!(self, Self::Table(_))
    }

    #[must_use]
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(value) => Some(value),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_integer(&self) -> Option<i64> {
        match self {
            Self::Integer(value) => Some(*value),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_float(&self) -> Option<f64> {
        match self {
            Self::Float(value) => Some(*value),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Boolean(value) => Some(*value),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_datetime(&self) -> Option<&str> {
        match self {
            Self::Datetime(value) => Some(value),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_array(&self) -> Option<&Vec<Value>> {
        match self {
            Self::Array(value) => Some(value),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_array_mut(&mut self) -> Option<&mut Vec<Value>> {
        match self {
            Self::Array(value) => Some(value),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_table(&self) -> Option<&Table> {
        match self {
            Self::Table(value) => Some(value),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_table_mut(&mut self) -> Option<&mut Table> {
        match self {
            Self::Table(value) => Some(value),
            _ => None,
        }
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.as_table()?.get(key)
    }

    #[must_use]
    pub fn get_mut(&mut self, key: &str) -> Option<&mut Value> {
        self.as_table_mut()?.get_mut(key)
    }
}

impl From<String> for Value {
    fn from(value: String) -> Self {
        Self::String(value)
    }
}

impl From<&str> for Value {
    fn from(value: &str) -> Self {
        Self::String(value.to_owned())
    }
}

impl From<i64> for Value {
    fn from(value: i64) -> Self {
        Self::Integer(value)
    }
}

impl From<i32> for Value {
    fn from(value: i32) -> Self {
        Self::Integer(value.into())
    }
}

impl From<f64> for Value {
    fn from(value: f64) -> Self {
        Self::Float(value)
    }
}

impl From<f32> for Value {
    fn from(value: f32) -> Self {
        Self::Float(value.into())
    }
}

impl From<bool> for Value {
    fn from(value: bool) -> Self {
        Self::Boolean(value)
    }
}

impl From<Vec<Value>> for Value {
    fn from(value: Vec<Value>) -> Self {
        Self::Array(value)
    }
}

impl From<Table> for Value {
    fn from(value: Table) -> Self {
        Self::Table(value)
    }
}

impl Index<&str> for Value {
    type Output = Value;

    fn index(&self, index: &str) -> &Self::Output {
        self.get(index)
            .unwrap_or_else(|| panic!("Acacia value has no table key '{index}'"))
    }
}

impl IndexMut<&str> for Value {
    fn index_mut(&mut self, index: &str) -> &mut Self::Output {
        self.get_mut(index)
            .unwrap_or_else(|| panic!("Acacia value has no table key '{index}'"))
    }
}

impl Index<usize> for Value {
    type Output = Value;

    fn index(&self, index: usize) -> &Self::Output {
        &self
            .as_array()
            .unwrap_or_else(|| panic!("Acacia value is not an array"))[index]
    }
}

impl IndexMut<usize> for Value {
    fn index_mut(&mut self, index: usize) -> &mut Self::Output {
        &mut self
            .as_array_mut()
            .unwrap_or_else(|| panic!("Acacia value is not an array"))[index]
    }
}

#[cfg(any(feature = "authoring", test))]
pub fn to_value<T>(value: T) -> Result<Value, ValueError>
where
    T: Serialize,
{
    ser::serialize(value)
}

pub fn from_value<T>(value: Value) -> Result<T, ValueError>
where
    T: DeserializeOwned,
{
    T::deserialize(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;
    use serde::Deserialize;

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Fixture {
        name: String,
        count: i32,
        enabled: bool,
        weights: Vec<f32>,
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct OptionalFixture {
        name: String,
        note: Option<String>,
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    enum Mode {
        Idle,
        Named(String),
        Pair(i32, bool),
        Config { enabled: bool },
    }

    #[test]
    fn serde_round_trip_uses_native_value_shapes() {
        let fixture = Fixture {
            name: "hero".to_owned(),
            count: 3,
            enabled: true,
            weights: vec![1.0, 2.5],
        };
        let value = to_value(&fixture).unwrap();
        assert_eq!(value["name"].as_str(), Some("hero"));
        assert_eq!(value["count"].as_integer(), Some(3));
        assert_eq!(from_value::<Fixture>(value).unwrap(), fixture);
    }

    #[test]
    fn absent_struct_fields_are_omitted_without_adding_a_null_variant() {
        let fixture = OptionalFixture {
            name: "hero".to_owned(),
            note: None,
        };
        let value = to_value(&fixture).unwrap();
        assert_eq!(value.as_table().unwrap().len(), 1);
        assert_eq!(value["name"].as_str(), Some("hero"));
        assert_eq!(from_value::<OptionalFixture>(value).unwrap(), fixture);
    }

    #[test]
    fn absent_array_elements_are_rejected_instead_of_changing_positions() {
        let error = to_value(vec![Some(1_i32), None]).unwrap_err();
        assert_eq!(error.to_string(), "null has no Acacia array representation");
    }

    #[test]
    fn direct_value_deserializer_supports_serde_enum_shapes() {
        for mode in [
            Mode::Idle,
            Mode::Named("player".to_owned()),
            Mode::Pair(7, true),
            Mode::Config { enabled: false },
        ] {
            let value = to_value(&mode).unwrap();
            assert_eq!(from_value::<Mode>(value).unwrap(), mode);
        }
    }

    #[test]
    fn direct_serializer_rejects_values_the_binary_tree_cannot_represent() {
        assert_eq!(
            to_value(None::<i32>).unwrap_err().to_string(),
            "null has no Acacia value representation"
        );
        assert_eq!(
            to_value(f64::NAN).unwrap_err().to_string(),
            "non-finite float has no Acacia value representation"
        );
        assert_eq!(
            from_value::<f64>(Value::Float(f64::INFINITY))
                .unwrap_err()
                .to_string(),
            "non-finite float cannot be deserialized"
        );
    }
}
