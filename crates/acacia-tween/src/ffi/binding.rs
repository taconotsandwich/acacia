use acacia_core::ComponentTypeId;
use acacia_scripting_core::{
    StatusCode,
    ffi::access::{read_world, write_world},
};

use crate::{TweenValueKind, typed_binding};

fn kind(value: u8) -> Option<TweenValueKind> {
    Some(match value {
        0 => TweenValueKind::Scalar,
        1 => TweenValueKind::Vector2,
        2 => TweenValueKind::Vector3,
        3 => TweenValueKind::Vector4,
        4 => TweenValueKind::Quaternion,
        5 => TweenValueKind::Color,
        _ => return None,
    })
}

unsafe fn path<'a>(bytes: *const u8, length: u32) -> Option<&'a str> {
    if bytes.is_null() || length == 0 || length > 4096 {
        return None;
    }
    // SAFETY: caller guarantees length readable bytes. Length is bounded above.
    std::str::from_utf8(unsafe { core::slice::from_raw_parts(bytes, length as usize) }).ok()
}

/// Register a byte-accessible field's immutable metadata.
///
/// # Safety
/// `bytes` points to `length` readable UTF-8 bytes throughout the call.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_binding_register(
    component: u32,
    bytes: *const u8,
    length: u32,
    value_kind: u8,
    offset: u32,
) -> StatusCode {
    super::error::boundary(|| {
        // SAFETY: forwarded caller guarantee; invalid length/null pointers are rejected.
        let (Some(path), Some(kind)) = (unsafe { path(bytes, length) }, kind(value_kind)) else {
            return StatusCode::InvalidArgument;
        };
        write_world(|world| {
            typed_binding::register_bytes(
                world,
                ComponentTypeId(component as usize),
                path,
                offset,
                kind,
            )
            .map_or_else(
                |error| {
                    super::error::status(error);
                    StatusCode::InvalidArgument
                },
                |()| StatusCode::Ok,
            )
        })
        .unwrap_or(StatusCode::InternalError)
    })
}

/// Resolve field metadata and validate its value type.
///
/// # Safety
/// `bytes` points to `length` readable UTF-8 bytes; `output` is writable
/// aligned storage for one u32.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tween_binding_resolve(
    component: u32,
    bytes: *const u8,
    length: u32,
    value_kind: u8,
    output: *mut u32,
) -> StatusCode {
    super::error::boundary(|| {
        if output.is_null() || !output.is_aligned() {
            return StatusCode::InvalidArgument;
        }
        // SAFETY: forwarded caller guarantee; invalid length/null pointers are rejected.
        let (Some(path), Some(kind)) = (unsafe { path(bytes, length) }, kind(value_kind)) else {
            return StatusCode::InvalidArgument;
        };
        read_world(|world| {
            match typed_binding::resolve(world, ComponentTypeId(component as usize), path, kind) {
                Ok(field) => {
                    // SAFETY: caller provides writable aligned storage.
                    unsafe {
                        output.write(field.byte_offset);
                    }
                    StatusCode::Ok
                }
                Err(error) => super::error::status(error),
            }
        })
        .unwrap_or(StatusCode::InternalError)
    })
}
