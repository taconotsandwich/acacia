use alloc::borrow::ToOwned;
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;
use core::ops::{Index, IndexMut};

use serde::Serialize;
use serde::de::DeserializeOwned;

mod de;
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

    /// Encode a `u64` in the value tree: values up to `i64::MAX` use
    /// [`Self::Integer`], and values above `i64::MAX` use their exact decimal
    /// [`Self::String`].
    #[must_use]
    pub fn from_u64(value: u64) -> Self {
        match i64::try_from(value) {
            Ok(value) => Self::Integer(value),
            Err(_) => Self::String(value.to_string()),
        }
    }

    /// Decode a `u64` written by [`Self::from_u64`], accepting non-negative
    /// integers and ASCII-trimmed decimal strings.
    #[must_use]
    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Self::Integer(value) => u64::try_from(*value).ok(),
            Self::String(value) => value.trim_ascii().parse::<u64>().ok(),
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

    fn index(&self, index: &str) -> &Value {
        self.get(index)
            .unwrap_or_else(|| panic!("Acacia value has no table key '{index}'"))
    }
}

impl IndexMut<&str> for Value {
    fn index_mut(&mut self, index: &str) -> &mut Value {
        self.get_mut(index)
            .unwrap_or_else(|| panic!("Acacia value has no table key '{index}'"))
    }
}

impl Index<usize> for Value {
    type Output = Value;

    fn index(&self, index: usize) -> &Value {
        &self
            .as_array()
            .unwrap_or_else(|| panic!("Acacia value is not an array"))[index]
    }
}

impl IndexMut<usize> for Value {
    fn index_mut(&mut self, index: usize) -> &mut Value {
        &mut self
            .as_array_mut()
            .unwrap_or_else(|| panic!("Acacia value is not an array"))[index]
    }
}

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

struct StackDecimalBuf {
    bytes: [u8; 64],
    len: usize,
}

impl StackDecimalBuf {
    const fn new() -> Self {
        Self { bytes: [0; 64], len: 0 }
    }

    fn as_str(&self) -> Option<&str> {
        core::str::from_utf8(&self.bytes[..self.len]).ok()
    }
}

impl fmt::Write for StackDecimalBuf {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let remaining = self.bytes.len().checked_sub(self.len).ok_or(fmt::Error)?;
        if text.len() > remaining {
            return Err(fmt::Error);
        }
        self.bytes[self.len..self.len + text.len()].copy_from_slice(text.as_bytes());
        self.len += text.len();
        Ok(())
    }
}

/// Convert an `f32` to the `f64` parsed from its shortest round-trip decimal
/// representation (for example `0.3_f32` becomes `0.3_f64`), so decimal text
/// formats emit the minimal `f32` literal while `(out as f32)` preserves the
/// exact `f32` bit pattern.
#[must_use]
pub fn f32_to_decimal_f64(value: f32) -> f64 {
    if !value.is_finite() || value == 0.0 || (value as i32) as f32 == value {
        return f64::from(value);
    }
    let mut buf = StackDecimalBuf::new();
    if fmt::Write::write_fmt(&mut buf, format_args!("{value:e}")).is_ok()
        && let Some(text) = buf.as_str()
        && let Ok(parsed) = text.parse::<f64>()
        && (parsed as f32).to_bits() == value.to_bits()
    {
        return parsed;
    }
    f64::from(value)
}

/// Encode an `f32` in a [`Value`] through [`f32_to_decimal_f64`].
#[must_use]
pub fn f32_to_value(value: f32) -> Value {
    Value::Float(f32_to_decimal_f64(value))
}

#[cfg(test)]
#[path = "tests/value/mod.rs"]
mod tests;
