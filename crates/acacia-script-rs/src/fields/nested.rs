//! `#[serializable]` struct and unit-enum script fields.
//!
//! A struct field is authored as a nested table or as literal dotted keys
//! (`stats = { hp = 3 }` or `"stats.hp" = 3`), the two spellings the managed
//! authored layer accepts for the leaf `stats.hp`. Its members overlay the
//! struct's current value one by one, so an unauthored member keeps its value,
//! and each member keeps its own former names. A list of structs is an array of
//! tables, each element starting from the struct's `Default`.
//!
//! A unit enum field is authored as a member name, its snake_case form, a
//! former name, or a declared integer, by the same rule the value-tree codec
//! reads an enum with.
//!
//! The `#[serializable]` derive implements [`FieldValue`] and [`FieldElement`]
//! for a type through the helpers here, and only when every member is itself a
//! [`FieldValue`].

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use acacia_binary::{Table, Value};
use acacia_tree::{TreeEnum, read_enum};

use super::{AuthoredFieldError, AuthoredScriptFields, FieldValue};

/// A `#[serializable]` struct readable member by member from an authored table.
///
/// Implemented by the `#[serializable]` derive beside the struct's
/// [`FieldValue`] impl.
pub trait FieldTable: FieldValue + Default {
    /// The type name a mismatch reports.
    const TYPE_NAME: &'static str;

    /// Overlay each member authored in `members` onto `self`.
    fn read_members(&mut self, members: &AuthoredScriptFields) -> Result<(), AuthoredFieldError>;

    /// Every member in authored form, keyed by member name.
    fn write_members(&self) -> Table;
}

/// The struct authored for `key`, starting from its `Default`, or `None` when
/// none of its members was authored.
pub fn read_table<T: FieldTable>(
    fields: &AuthoredScriptFields,
    key: &str,
) -> Result<Option<T>, AuthoredFieldError> {
    let mut value = T::default();
    let authored = overlay(&mut value, fields, key, &[])?;
    Ok(authored.then_some(value))
}

/// Overlay the members authored for `key`, or for its former keys, onto
/// `target`.
pub fn read_table_into<T: FieldTable>(
    target: &mut T,
    fields: &AuthoredScriptFields,
    key: &str,
    former_keys: &[&str],
) -> Result<(), AuthoredFieldError> {
    overlay(target, fields, key, former_keys).map(|_| ())
}

/// Overlay the members authored for `key` onto `target`, answering whether
/// any was authored.
fn overlay<T: FieldTable>(
    target: &mut T,
    fields: &AuthoredScriptFields,
    key: &str,
    former_keys: &[&str],
) -> Result<bool, AuthoredFieldError> {
    let Some(members) = fields.nested(key, former_keys, T::TYPE_NAME)? else {
        return Ok(false);
    };
    target
        .read_members(&members)
        .map_err(|error| error.within(key))?;
    Ok(true)
}

/// The list of structs authored for `key`: each element table read onto the
/// struct's `Default`.
pub fn read_table_list<T: FieldTable>(
    fields: &AuthoredScriptFields,
    key: &str,
) -> Result<Option<Vec<T>>, AuthoredFieldError> {
    let Some(elements) = fields.nested_list(key, &[], T::TYPE_NAME)? else {
        return Ok(None);
    };
    elements
        .iter()
        .enumerate()
        .map(|(index, members)| {
            let mut value = T::default();
            value
                .read_members(members)
                .map_err(|error| error.within(&format!("{key}[{index}]")))?;
            Ok(value)
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

/// A struct's authored form: a nested table of its members.
pub fn table_to_authored<T: FieldTable>(value: &T) -> Value {
    Value::Table(value.write_members())
}

/// The enum member authored for `key`, or `None` when it was not authored.
pub fn read_enum_field<T: TreeEnum>(
    fields: &AuthoredScriptFields,
    key: &str,
) -> Result<Option<T>, AuthoredFieldError> {
    fields
        .value(key)
        .map(|value| enum_member(value, || String::from(key)))
        .transpose()
}

/// The list of enum members authored for `key`.
pub fn read_enum_list<T: TreeEnum>(
    fields: &AuthoredScriptFields,
    key: &str,
) -> Result<Option<Vec<T>>, AuthoredFieldError> {
    let items = match fields.value(key) {
        None => return Ok(None),
        Some(Value::Array(items)) => items,
        Some(_) => {
            return Err(AuthoredFieldError::TypeMismatch {
                field: String::from(key),
                expected: T::TYPE_NAME,
                detail: String::from("expected an array of enum members"),
            });
        }
    };
    items
        .iter()
        .enumerate()
        .map(|(index, item)| enum_member(item, || format!("{key}[{index}]")))
        .collect::<Result<Vec<_>, _>>()
        .map(Some)
}

/// One authored enum member, a mismatch reported against `label`.
fn enum_member<T: TreeEnum>(
    value: &Value,
    label: impl FnOnce() -> String,
) -> Result<T, AuthoredFieldError> {
    read_enum(value).map_err(|error| AuthoredFieldError::TypeMismatch {
        field: label(),
        expected: T::TYPE_NAME,
        detail: String::from(error.detail()),
    })
}

/// An enum member's authored form: its declared name.
pub fn enum_to_authored<T: TreeEnum>(value: &T) -> Value {
    Value::String(String::from(value.name()))
}
