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
mod tests {
    use super::{
        byte_item, int32_item, integer_in_range, require_array_between, singles, to_asset_id,
        to_char, to_double, to_finite_single, to_single, to_uuid,
    };
    use acacia_binary::Value;
    use alloc::string::{String, ToString};
    use alloc::vec;

    fn text(value: &str) -> Value {
        Value::String(String::from(value))
    }

    #[test]
    fn integers_must_fit_the_managed_range() {
        assert_eq!(
            integer_in_range(&Value::Integer(300), -128, 127, "SByte")
                .expect_err("range")
                .to_string(),
            "Expected an integer in SByte range (-128 to 127), found the integer 300."
        );
        assert_eq!(
            integer_in_range(&text("1"), 0, 255, "Byte")
                .expect_err("text")
                .to_string(),
            "Expected an integer, found the string '1'."
        );
    }

    #[test]
    fn floats_take_integers_and_stay_finite() {
        assert_eq!(to_double(&Value::Integer(3)), Ok(3.0));
        assert_eq!(
            to_double(&Value::Boolean(true))
                .expect_err("bool")
                .to_string(),
            "Expected a number, found true."
        );
        assert_eq!(
            to_single(&Value::Float(1e300))
                .expect_err("wide")
                .to_string(),
            "Expected a number in Single range, found the number 1E+300."
        );
        assert_eq!(
            to_finite_single(&Value::Float(1e300), "x")
                .expect_err("wide")
                .to_string(),
            "Array item x must be a finite number in Single range."
        );
        assert_eq!(
            to_finite_single(&text("1"), "y")
                .expect_err("text")
                .to_string(),
            "Array item y must be numeric."
        );
    }

    #[test]
    fn a_char_is_one_utf16_unit() {
        assert_eq!(to_char(&text("é")), Ok('é'));
        assert_eq!(
            to_char(&text("\u{1F600}")).expect_err("pair").to_string(),
            "Expected a single character, found the string '\u{1F600}'."
        );
        assert!(to_char(&text("ab")).is_err());
        assert!(to_char(&text("")).is_err());
    }

    #[test]
    fn guids_read_only_the_hyphenated_form() {
        let id = "00112233-4455-6677-8899-AABBCCDDEEFF";
        assert_eq!(
            to_uuid(&text(&alloc::format!(" {id} ")))
                .expect("trimmed")
                .to_string(),
            id.to_lowercase()
        );
        assert_eq!(
            to_uuid(&text("00112233445566778899aabbccddeeff"))
                .expect_err("plain")
                .to_string(),
            "Expected a GUID in xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx form, found the string '00112233445566778899aabbccddeeff'."
        );
    }

    #[test]
    fn asset_ids_take_every_guid_form_but_nil() {
        let id = "6f9619ff-8b86-d011-b42d-00cf4fc964ff";
        let expected = Some(uuid::Uuid::try_parse(id).expect("id"));
        assert_eq!(to_asset_id(&text("")), Ok(None));
        assert_eq!(to_asset_id(&text(id)), Ok(expected));
        assert_eq!(to_asset_id(&text(&id.replace('-', ""))), Ok(expected));
        assert_eq!(
            to_asset_id(&text(&alloc::format!("{{{id}}}"))),
            Ok(expected)
        );
        assert_eq!(to_asset_id(&text(&alloc::format!("({id})"))), Ok(expected));
        for bad in [
            " ",
            "00000000-0000-0000-0000-000000000000",
            "urn:uuid:6f9619ff-8b86-d011-b42d-00cf4fc964ff",
            "nope",
        ] {
            assert_eq!(
                to_asset_id(&text(bad)).expect_err(bad).to_string(),
                alloc::format!("Expected an asset id, found the string '{bad}'.")
            );
        }
    }

    #[test]
    fn arrays_need_their_length_and_items_their_range() {
        assert_eq!(
            singles(
                &Value::Array(vec![Value::Integer(1)]),
                "ToVector2",
                ["x", "y"]
            )
            .expect_err("short")
            .to_string(),
            "ToVector2 expected 2 elements, got 1."
        );
        assert_eq!(
            singles(&Value::Integer(1), "ToVector2", ["x", "y"])
                .expect_err("scalar")
                .to_string(),
            "ToVector2 expected an array."
        );
        assert_eq!(
            require_array_between(&Value::Array(vec![]), 3, 4, "ToColor")
                .expect_err("empty")
                .to_string(),
            "ToColor expected 3 or 4 elements, got 0."
        );
        assert_eq!(
            int32_item(&Value::Integer(i64::from(i32::MAX) + 1), "x")
                .expect_err("wide")
                .to_string(),
            "Array item x must be an integer in Int32 range."
        );
        assert_eq!(
            byte_item(&Value::Integer(256), "r")
                .expect_err("wide")
                .to_string(),
            "Array item r must be an integer from 0 to 255."
        );
    }
}
