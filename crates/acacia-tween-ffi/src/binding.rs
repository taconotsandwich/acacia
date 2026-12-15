use acacia_core::ComponentTypeId;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::abi::utf8;
use acacia_scripting_core::{
    StatusCode,
    ffi::access::{read_world, write_world},
};
use acacia_scripting_core::{abi::ArgError, report};

use acacia_tween::typed_binding;

unsafe fn path<'a>(bytes: *const u8, length: u32) -> Option<&'a str> {
    if length == 0 || length > 4096 {
        return None;
    }
    // SAFETY: caller guarantees length readable bytes. Length is bounded above.
    match unsafe { utf8(bytes, length) } {
        Ok(path) => Some(path),
        Err(err) => {
            report("bytes", err);
            None
        }
    }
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
    value_shape: u8,
    offset: u32,
) -> StatusCode {
    super::error::boundary(|| {
        // SAFETY: forwarded caller guarantee; invalid length/null pointers are rejected.
        let (Some(path), Some(shape)) = (unsafe { path(bytes, length) }, crate::value_shape(value_shape)) else {
            return StatusCode::InvalidArgument;
        };
        write_world(|world| {
            typed_binding::register_bytes(
                world,
                ComponentTypeId::from_raw_unchecked(component as usize),
                path,
                offset,
                shape,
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
    value_shape: u8,
    output: Out<'_, u32>,
) -> StatusCode {
    super::error::boundary(|| {
        if output.is_null() {
            return report("output", ArgError::Null { len: None });
        }
        // SAFETY: caller supplies length readable bytes for the call.
        let (Some(path), Some(shape)) = (unsafe { path(bytes, length) }, crate::value_shape(value_shape)) else {
            return StatusCode::InvalidArgument;
        };
        read_world(|world| {
            let component = ComponentTypeId::from_raw_unchecked(component as usize);
            match typed_binding::resolve(world, component, path, shape) {
                Ok(field) => {
                    output.write(field.byte_offset);
                    StatusCode::Ok
                }
                Err(error) => super::error::status(error),
            }
        })
        .unwrap_or(StatusCode::InternalError)
    })
}
