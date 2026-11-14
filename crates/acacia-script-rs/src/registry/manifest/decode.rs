//! Authored-value validation: the leaf helpers the entry points and record
//! walkers share.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::{String, ToString};

use acacia_binary::Value;
use acacia_scripting_core::authored_fields::{AuthoredFieldError, AuthoredScriptFields};
use acacia_scripting_core::glam::{Quat, Vec2, Vec3, Vec4};
use uuid::Uuid;

use crate::registry::ScriptFieldInfo;
use crate::registry::records::{FieldContainer, FieldKind};

/// Run one declared field's default through the same typed reader the attach
/// path applies to authored values, discarding the decoded result.
pub(super) fn check_default_value(
    table: &AuthoredScriptFields,
    field: &ScriptFieldInfo,
) -> Result<(), AuthoredFieldError> {
    let key = field.name.as_str();
    // A set reads like a list; a dictionary is a list of `{ Key, Value }`
    // rows, its two members the row's.
    if field.container != FieldContainer::Single {
        match field.kind {
            FieldKind::Bool => table.read_list::<bool>(key).map(drop),
            FieldKind::I8 => table.read_list::<i8>(key).map(drop),
            FieldKind::I16 => table.read_list::<i16>(key).map(drop),
            FieldKind::I32 => table.read_list::<i32>(key).map(drop),
            FieldKind::I64 => table.read_list::<i64>(key).map(drop),
            FieldKind::U8 => table.read_list::<u8>(key).map(drop),
            FieldKind::U16 => table.read_list::<u16>(key).map(drop),
            FieldKind::U32 => table.read_list::<u32>(key).map(drop),
            FieldKind::U64 => table.read_list::<u64>(key).map(drop),
            FieldKind::F32 => table.read_list::<f32>(key).map(drop),
            FieldKind::F64 => table.read_list::<f64>(key).map(drop),
            FieldKind::Char => table.read_list::<char>(key).map(drop),
            FieldKind::String => table.read_list::<String>(key).map(drop),
            FieldKind::Vec2 => table.read_list::<Vec2>(key).map(drop),
            FieldKind::Vec3 => table.read_list::<Vec3>(key).map(drop),
            FieldKind::Vec4 => table.read_list::<Vec4>(key).map(drop),
            FieldKind::Quat => table.read_list::<Quat>(key).map(drop),
            FieldKind::NodeRef | FieldKind::AssetRef => {
                let texts = table.read_list::<String>(key)?;
                for (index, text) in texts.iter().flatten().enumerate() {
                    check_ref_uuid(text, &format!("{key}[{index}]"))?;
                }
                Ok(())
            }
            FieldKind::Table => {
                let elements = table.nested_list(key, &[], "struct")?;
                for (index, members) in elements.iter().flatten().enumerate() {
                    let slot = format!("{key}[{index}]");
                    if field.container == FieldContainer::Dictionary {
                        check_row(members, field, &slot)?;
                    }
                    check_members(members, field).map_err(|e| e.within(&slot))?;
                }
                Ok(())
            }
            FieldKind::Enum => match table.value(key) {
                None => Ok(()),
                Some(Value::Array(items)) => {
                    items.iter().enumerate().try_for_each(|(index, item)| {
                        check_variant(item, field.variants, &format!("{key}[{index}]"))
                    })
                }
                Some(_) => Err(AuthoredFieldError::TypeMismatch {
                    field: key.to_owned(),
                    expected: "enum member",
                    detail: "expected an array of enum members".to_owned(),
                }),
            },
        }
    } else {
        match field.kind {
            FieldKind::Bool => table.read_bool(key).map(drop),
            FieldKind::I8 => table.read_i8(key).map(drop),
            FieldKind::I16 => table.read_i16(key).map(drop),
            FieldKind::I32 => table.read_i32(key).map(drop),
            FieldKind::I64 => table.read_i64(key).map(drop),
            FieldKind::U8 => table.read_u8(key).map(drop),
            FieldKind::U16 => table.read_u16(key).map(drop),
            FieldKind::U32 => table.read_u32(key).map(drop),
            FieldKind::U64 => table.read_u64(key).map(drop),
            FieldKind::F32 => table.read_f32(key).map(drop),
            FieldKind::F64 => table.read_f64(key).map(drop),
            FieldKind::Char => table.read_char(key).map(drop),
            FieldKind::String => table.read_string(key).map(drop),
            FieldKind::Vec2 => table.read_vec2(key).map(drop),
            FieldKind::Vec3 => table.read_vec3(key).map(drop),
            FieldKind::Vec4 => table.read_vec4(key).map(drop),
            FieldKind::Quat => table.read_quat(key).map(drop),
            FieldKind::NodeRef | FieldKind::AssetRef => {
                if let Some(text) = table.read_string(key)? {
                    check_ref_uuid(&text, key)?;
                }
                Ok(())
            }
            FieldKind::Table => match table.nested(key, &[], "struct")? {
                Some(members) => check_members(&members, field).map_err(|e| e.within(key)),
                None => Ok(()),
            },
            FieldKind::Enum => match table.value(key) {
                Some(value) => check_variant(value, field.variants, key),
                None => Ok(()),
            },
        }
    }
}

/// Run each member default of a struct field through its own check.
fn check_members(
    members: &AuthoredScriptFields,
    field: &ScriptFieldInfo,
) -> Result<(), AuthoredFieldError> {
    field
        .children
        .iter()
        .try_for_each(|child| check_default_value(members, child))
}

/// Check that a dictionary row holds both its `Key` and its `Value`.
fn check_row(
    row: &AuthoredScriptFields,
    field: &ScriptFieldInfo,
    slot: &str,
) -> Result<(), AuthoredFieldError> {
    match field
        .children
        .iter()
        .find(|role| row.value(&role.name).is_none())
    {
        None => Ok(()),
        Some(role) => Err(AuthoredFieldError::TypeMismatch {
            field: slot.to_owned(),
            expected: "dictionary",
            detail: format!("the row has no `{}`", role.name),
        }),
    }
}

/// Validate an enum default: the name of one of its variants, as the plugin
/// renders it.
fn check_variant(value: &Value, variants: &[&str], slot: &str) -> Result<(), AuthoredFieldError> {
    match value {
        Value::String(name) if variants.contains(&name.as_str()) => Ok(()),
        other => Err(AuthoredFieldError::TypeMismatch {
            field: slot.to_owned(),
            expected: "enum member",
            detail: format!("expected one of {variants:?}, found {other:?}"),
        }),
    }
}

/// Validate a reference field's authored text: empty (after trimming) means
/// unset, anything else must parse as a UUID. Mirrors the plugin-side
/// reference reader's rule, restated here because that reader lives behind the
/// `plugin` feature the host does not enable.
fn check_ref_uuid(text: &str, slot: &str) -> Result<(), AuthoredFieldError> {
    let trimmed = text.trim_ascii();
    if trimmed.is_empty() {
        return Ok(());
    }
    Uuid::parse_str(trimmed)
        .map(drop)
        .map_err(|e| AuthoredFieldError::TypeMismatch {
            field: slot.to_owned(),
            expected: "reference UUID",
            detail: e.to_string(),
        })
}
