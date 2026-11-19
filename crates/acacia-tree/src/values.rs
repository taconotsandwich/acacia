//! The strict conversions from a stored value to a field, with the managed
//! `DataValueReader` messages: an integer field takes only an integer in range, a float
//! field an integer or a number that stays finite, an array an exact length.

use crate::error::TreeError;
use crate::text::{describe, round_trip};
use acacia_binary::Value;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use uuid::Uuid;

/// "Expected {what}, found {value}."
pub(crate) fn expected(what: &str, value: &Value) -> TreeError {
    TreeError::new(format!("Expected {what}, found {}.", describe(value)))
}

pub(crate) fn to_i64(value: &Value) -> Result<i64, TreeError> {
    match value {
        Value::Integer(number) => Ok(*number),
        other => Err(expected("an integer", other)),
    }
}

/// An integer within `least..=most`; `type_name` is the managed type name ("Int32").
pub(crate) fn integer_in_range(
    value: &Value,
    least: i64,
    most: i64,
    type_name: &str,
) -> Result<i64, TreeError> {
    let number = to_i64(value)?;
    if (least..=most).contains(&number) {
        Ok(number)
    } else {
        Err(expected(
            &format!("an integer in {type_name} range ({least} to {most})"),
            value,
        ))
    }
}

pub(crate) fn to_double(value: &Value) -> Result<f64, TreeError> {
    let number = match value {
        Value::Integer(integer) => *integer as f64,
        Value::Float(real) => *real,
        other => return Err(expected("a number", other)),
    };
    if number.is_finite() {
        Ok(number)
    } else {
        Err(expected("a finite number", value))
    }
}

/// A double narrowed to a single, which must stay finite.
pub(crate) fn to_single(value: &Value) -> Result<f32, TreeError> {
    let number = to_double(value)? as f32;
    if number.is_finite() {
        Ok(number)
    } else {
        Err(expected("a number in Single range", value))
    }
}

/// An array item read as a single: an integer converts directly, a number narrows.
pub(crate) fn to_finite_single(value: &Value, label: &str) -> Result<f32, TreeError> {
    let number = match value {
        Value::Integer(integer) => *integer as f32,
        Value::Float(real) => *real as f32,
        _ => {
            return Err(TreeError::new(format!(
                "Array item {label} must be numeric."
            )));
        }
    };
    if number.is_finite() {
        Ok(number)
    } else {
        Err(TreeError::new(format!(
            "Array item {label} must be a finite number in Single range."
        )))
    }
}

pub(crate) fn to_boolean(value: &Value) -> Result<bool, TreeError> {
    match value {
        Value::Boolean(flag) => Ok(*flag),
        other => Err(expected("true or false", other)),
    }
}

pub(crate) fn to_text(value: &Value) -> Result<String, TreeError> {
    match value {
        Value::String(text) => Ok(text.clone()),
        other => Err(expected("a string", other)),
    }
}

/// One UTF-16 unit that is not a surrogate, the range a managed `char` holds.
pub(crate) fn to_char(value: &Value) -> Result<char, TreeError> {
    if let Value::String(text) = value {
        let mut chars = text.chars();
        if let (Some(character), None) = (chars.next(), chars.next())
            && u32::from(character) <= 0xFFFF
        {
            return Ok(character);
        }
    }
    Err(expected("a single character", value))
}

/// A GUID in its 36-character hyphenated form; surrounding white space is ignored.
pub(crate) fn to_uuid(value: &Value) -> Result<Uuid, TreeError> {
    if let Value::String(text) = value {
        let text = text.trim();
        if text.len() == 36
            && let Ok(uuid) = Uuid::try_parse(text)
        {
            return Ok(uuid);
        }
    }
    Err(expected(
        "a GUID in xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx form",
        value,
    ))
}

/// An asset id, as the managed `AssetId.TryParse` reads one: a non-nil GUID, hyphenated,
/// plain hex, or wrapped in braces or parentheses. `None` for the empty string, the unset
/// form.
pub(crate) fn to_asset_id(value: &Value) -> Result<Option<Uuid>, TreeError> {
    let Value::String(text) = value else {
        return Err(expected("an asset id", value));
    };
    if text.is_empty() {
        return Ok(None);
    }
    let trimmed = text.trim();
    let parsed = if trimmed.starts_with("urn:") {
        None
    } else if trimmed.len() == 38 && trimmed.starts_with('(') && trimmed.ends_with(')') {
        Uuid::try_parse(&trimmed[1..37]).ok()
    } else {
        Uuid::try_parse(trimmed).ok()
    };
    match parsed {
        Some(uuid) if !uuid.is_nil() => Ok(Some(uuid)),
        _ => Err(expected("an asset id", value)),
    }
}

/// An array of exactly `count` items; `name` is the managed reader's name ("ToVector3").
pub(crate) fn require_array<'a>(
    value: &'a Value,
    count: usize,
    name: &str,
) -> Result<&'a [Value], TreeError> {
    let items = array_items(value, name)?;
    if items.len() == count {
        Ok(items)
    } else {
        Err(TreeError::new(format!(
            "{name} expected {count} elements, got {}.",
            items.len()
        )))
    }
}

/// An array of `least` or `most` items.
pub(crate) fn require_array_between<'a>(
    value: &'a Value,
    least: usize,
    most: usize,
    name: &str,
) -> Result<&'a [Value], TreeError> {
    let items = array_items(value, name)?;
    if (least..=most).contains(&items.len()) {
        Ok(items)
    } else {
        Err(TreeError::new(format!(
            "{name} expected {least} or {most} elements, got {}.",
            items.len()
        )))
    }
}

fn array_items<'a>(value: &'a Value, name: &str) -> Result<&'a [Value], TreeError> {
    match value {
        Value::Array(items) => Ok(items),
        _ => Err(TreeError::new(format!("{name} expected an array."))),
    }
}

/// `N` array items read as singles, labelled in errors.
pub(crate) fn singles<const N: usize>(
    value: &Value,
    name: &str,
    labels: [&str; N],
) -> Result<[f32; N], TreeError> {
    let items = require_array(value, N, name)?;
    let mut numbers = [0.0; N];
    for (index, label) in labels.into_iter().enumerate() {
        numbers[index] = to_finite_single(&items[index], label)?;
    }
    Ok(numbers)
}

/// `N` array items read as `i32`, labelled in errors.
pub(crate) fn int32s<const N: usize>(
    value: &Value,
    name: &str,
    labels: [&str; N],
) -> Result<[i32; N], TreeError> {
    let items = require_array(value, N, name)?;
    let mut numbers = [0; N];
    for (index, label) in labels.into_iter().enumerate() {
        numbers[index] = int32_item(&items[index], label)?;
    }
    Ok(numbers)
}

pub(crate) fn int32_item(value: &Value, label: &str) -> Result<i32, TreeError> {
    match value {
        Value::Integer(number) => i32::try_from(*number).ok(),
        _ => None,
    }
    .ok_or_else(|| {
        TreeError::new(format!(
            "Array item {label} must be an integer in Int32 range."
        ))
    })
}

pub(crate) fn byte_item(value: &Value, label: &str) -> Result<u8, TreeError> {
    match value {
        Value::Integer(number) => u8::try_from(*number).ok(),
        _ => None,
    }
    .ok_or_else(|| {
        TreeError::new(format!(
            "Array item {label} must be an integer from 0 to 255."
        ))
    })
}

/// A single as stored: a finite double.
pub(crate) fn single_value(value: f32) -> Result<Value, TreeError> {
    double_value(f64::from(value))
}

/// A double as stored, which must be finite.
pub(crate) fn double_value(value: f64) -> Result<Value, TreeError> {
    if value.is_finite() {
        Ok(Value::Float(value))
    } else {
        Err(TreeError::new(format!(
            "{} is not a finite number.",
            round_trip(value)
        )))
    }
}

pub(crate) fn singles_value(values: &[f32]) -> Result<Value, TreeError> {
    values
        .iter()
        .map(|value| single_value(*value))
        .collect::<Result<Vec<_>, _>>()
        .map(Value::Array)
}

pub(crate) fn integers_value(values: &[i64]) -> Value {
    Value::Array(values.iter().copied().map(Value::Integer).collect())
}

/// The message of a managed `ArgumentOutOfRangeException` an engine type's constructor
/// throws, as a reader rethrows it: `"{reader}: {message} (Parameter '{parameter}')"`,
/// then the actual value on the next line.
pub(crate) fn out_of_range(
    reader: &str,
    message: &str,
    parameter: &str,
    actual: &str,
) -> TreeError {
    TreeError::new(format!(
        "{reader}: {message} (Parameter '{parameter}')\nActual value was {actual}."
    ))
}

#[cfg(test)]
#[path = "tests/values.rs"]
mod tests;
