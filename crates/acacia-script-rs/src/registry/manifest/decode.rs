//! Pointer decoding and value validation: the leaf helpers the entry points
//! and record walkers share.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::{String, ToString};

use acacia_scripting_core::authored_fields::{AuthoredFieldError, AuthoredScriptFields};
use acacia_scripting_core::glam::{Quat, Vec2, Vec3, Vec4};
use uuid::Uuid;

use crate::abi::FieldKind;
use crate::registry::ScriptFieldInfo;

/// Run one declared field's default through the same typed reader the attach
/// path applies to authored values, discarding the decoded result.
pub(super) fn check_default_value(
    table: &AuthoredScriptFields,
    field: &ScriptFieldInfo,
) -> Result<(), AuthoredFieldError> {
    let key = field.name.as_str();
    if field.list {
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
        }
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

/// Copy a `(ptr, len)` UTF-8 span into an owned `String`. `len == 0` yields the
/// empty string. Returns `None` for a null pointer (with `len > 0`) or invalid
/// UTF-8.
///
/// # Safety
///
/// When `len > 0`, `ptr` must point to `len` readable bytes.
pub(in crate::registry) unsafe fn read_manifest_str(ptr: *const u8, len: usize) -> Option<String> {
    if len == 0 {
        return Some(String::new());
    }
    if ptr.is_null() {
        return None;
    }
    // SAFETY: caller guarantees `ptr` is valid for `len` bytes.
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len) };
    core::str::from_utf8(bytes).ok().map(|s| s.to_owned())
}
