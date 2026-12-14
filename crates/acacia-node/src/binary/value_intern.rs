use alloc::format;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use alloc::string::{String, ToString};
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use alloc::vec::Vec;

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use crate::error::NodeError;

use super::entries::Entries;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use super::entries::EntryBuilder;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use super::layout::ENTRY_SIZE;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
use super::layout::VALUE_REFERENCE_BIT;

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub(super) const VALUE_TAG_STRING: u8 = 0;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
const VALUE_TAG_INTEGER: u8 = 1;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
const VALUE_TAG_FLOAT: u8 = 2;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub(super) const VALUE_TAG_BOOLEAN: u8 = 3;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
const VALUE_TAG_DATETIME: u8 = 4;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
const VALUE_TAG_ARRAY: u8 = 5;
#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub(super) const VALUE_TAG_TABLE: u8 = 6;

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub(super) struct ValueStringCounts {
    counts: std::collections::HashMap<String, usize>,
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
impl ValueStringCounts {
    pub(super) fn new() -> Self {
        Self {
            counts: std::collections::HashMap::new(),
        }
    }

    pub(super) fn count_value(&mut self, value: &acacia_binary::Value) {
        match value {
            acacia_binary::Value::String(text) | acacia_binary::Value::Datetime(text) => {
                self.count_text(text);
            }
            acacia_binary::Value::Array(values) => {
                for value in values {
                    self.count_value(value);
                }
            }
            acacia_binary::Value::Table(table) => self.count_table(table),
            acacia_binary::Value::Integer(_) | acacia_binary::Value::Float(_) | acacia_binary::Value::Boolean(_) => {}
        }
    }

    pub(super) fn count_table(&mut self, table: &acacia_binary::Table) {
        for (key, value) in table {
            self.count_text(key);
            self.count_value(value);
        }
    }

    fn count_text(&mut self, text: &str) {
        let count = self.counts.entry(text.to_string()).or_default();
        *count = count.saturating_add(1);
    }

    /// Interning a payload costs one offset slot in the entry table and stores
    /// the bytes once; inlining stores them at every occurrence. It pays once
    /// the repeated bytes it removes outweigh that slot. A tie stays inline,
    /// which keeps the entry table smaller for the same file size.
    fn should_intern(&self, text: &str) -> bool {
        let occurrences = self.counts.get(text).copied().unwrap_or(0);
        occurrences
            .saturating_sub(1)
            .checked_mul(text.len())
            .is_none_or(|bytes| bytes > ENTRY_SIZE)
    }
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub(super) fn encode_packed_value(
    value: &acacia_binary::Value,
    counts: &ValueStringCounts,
    entries: &mut EntryBuilder,
) -> Result<Vec<u8>, NodeError> {
    let mut output = Vec::new();
    write_packed_value(&mut output, value, counts, entries)?;
    Ok(output)
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
fn write_packed_value(
    output: &mut Vec<u8>,
    value: &acacia_binary::Value,
    counts: &ValueStringCounts,
    entries: &mut EntryBuilder,
) -> Result<(), NodeError> {
    match value {
        acacia_binary::Value::String(text) => {
            output.push(VALUE_TAG_STRING);
            write_packed_text(output, text, counts, entries)?;
        }
        acacia_binary::Value::Integer(value) => {
            output.push(VALUE_TAG_INTEGER);
            output.extend_from_slice(&value.to_le_bytes());
        }
        acacia_binary::Value::Float(value) => {
            output.push(VALUE_TAG_FLOAT);
            output.extend_from_slice(&value.to_le_bytes());
        }
        acacia_binary::Value::Boolean(value) => {
            output.push(VALUE_TAG_BOOLEAN);
            output.push(u8::from(*value));
        }
        acacia_binary::Value::Datetime(text) => {
            output.push(VALUE_TAG_DATETIME);
            write_packed_text(output, text, counts, entries)?;
        }
        acacia_binary::Value::Array(values) => {
            output.push(VALUE_TAG_ARRAY);
            write_value_count(output, values.len(), "array")?;
            for value in values {
                write_packed_value(output, value, counts, entries)?;
            }
        }
        acacia_binary::Value::Table(table) => {
            output.push(VALUE_TAG_TABLE);
            write_value_count(output, table.len(), "table")?;
            for (key, value) in table {
                write_packed_text(output, key, counts, entries)?;
                write_packed_value(output, value, counts, entries)?;
            }
        }
    }
    Ok(())
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
fn write_value_count(output: &mut Vec<u8>, len: usize, label: &str) -> Result<(), NodeError> {
    let len = u32::try_from(len).map_err(|_| NodeError::BinarySer(format!("{label} has more than u32::MAX values")))?;
    output.extend_from_slice(&len.to_le_bytes());
    Ok(())
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
fn write_packed_text(
    output: &mut Vec<u8>,
    text: &str,
    counts: &ValueStringCounts,
    entries: &mut EntryBuilder,
) -> Result<(), NodeError> {
    if counts.should_intern(text) {
        let index = entries.add(text)?;
        if index >= VALUE_REFERENCE_BIT {
            return Err(NodeError::BinarySer(
                "interned value entry index must be less than 2^31".to_string(),
            ));
        }
        output.extend_from_slice(&(index | VALUE_REFERENCE_BIT).to_le_bytes());
        return Ok(());
    }

    let len = u32::try_from(text.len())
        .map_err(|_| NodeError::BinarySer("inline string length exceeds u32::MAX".to_string()))?;
    if len >= VALUE_REFERENCE_BIT {
        return Err(NodeError::BinarySer(
            "inline string length must be less than 2^31".to_string(),
        ));
    }
    output.extend_from_slice(&len.to_le_bytes());
    output.extend_from_slice(text.as_bytes());
    Ok(())
}

pub(super) fn decode_packed_value(
    bytes: &[u8],
    entries: &Entries<'_>,
) -> Result<acacia_binary::Value, acacia_binary::BinaryError> {
    let mut position = 0;
    let value = acacia_binary::binary_value::ValueDecode { entries: Some(entries) }.decode(bytes, &mut position)?;
    if position != bytes.len() {
        return Err(acacia_binary::BinaryError::Deserialize(format!(
            "byte {}: {} trailing byte(s) after complete value",
            position,
            bytes.len() - position
        )));
    }
    Ok(value)
}
