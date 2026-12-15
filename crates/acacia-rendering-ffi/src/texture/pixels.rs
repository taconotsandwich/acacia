use acacia_gpu::runtime_texture::{RuntimeTexture, RuntimeTextureRegistry};
use acacia_rhi::Handle;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{ArgError, Out, copy_truncating, out_slice, slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::report;

/// Set a single pixel on a runtime Texture2D (CPU buffer).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_texture_set_pixel(
    handle: u64,
    x: i32,
    y: i32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if x < 0 || y < 0 {
            set_last_error("pixel coordinates must be non-negative");
            return StatusCode::InvalidArgument;
        }
        match with_world_mut(|world| {
            let reg = world.resource_mut::<RuntimeTextureRegistry>();
            let h: Handle<RuntimeTexture> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            if reg.set_pixel(h, x as u32, y as u32, r, g, b, a) {
                StatusCode::Ok
            } else {
                set_last_error("invalid handle or pixel out of bounds");
                StatusCode::InvalidArgument
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Get a single pixel from a runtime Texture2D (CPU buffer).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_texture_get_pixel(
    handle: u64,
    x: i32,
    y: i32,
    out_r: Out<'_, f32>,
    out_g: Out<'_, f32>,
    out_b: Out<'_, f32>,
    out_a: Out<'_, f32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_r.is_null() {
            return report("out_r", ArgError::Null { len: None });
        }
        if out_g.is_null() {
            return report("out_g", ArgError::Null { len: None });
        }
        if out_b.is_null() {
            return report("out_b", ArgError::Null { len: None });
        }
        if out_a.is_null() {
            return report("out_a", ArgError::Null { len: None });
        }
        if x < 0 || y < 0 {
            set_last_error("pixel coordinates must be non-negative");
            return StatusCode::InvalidArgument;
        }

        match with_world(|world| {
            let reg = world.resource::<RuntimeTextureRegistry>();
            let h: Handle<RuntimeTexture> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            match reg.get_pixel(h, x as u32, y as u32) {
                Some(px) => {
                    out_r.write(px[0]);
                    out_g.write(px[1]);
                    out_b.write(px[2]);
                    out_a.write(px[3]);
                    StatusCode::Ok
                }
                None => {
                    set_last_error("invalid handle or pixel out of bounds");
                    StatusCode::InvalidArgument
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Replace the entire CPU pixel buffer of a Texture2D.
///
/// # Safety
///
/// `data` points to `len` readable bytes, or `len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_runtime_texture_set_pixels(handle: u64, data: *const u8, len: i32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `data` as `len` readable bytes.
        let data = match unsafe { slice(data, len) } {
            Ok(data) => data,
            Err(err) => return report("data", err),
        };

        match with_world_mut(|world| {
            let reg = world.resource_mut::<RuntimeTextureRegistry>();
            let h: Handle<RuntimeTexture> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            if reg.set_pixels(h, data) {
                StatusCode::Ok
            } else {
                set_last_error("invalid handle or data length mismatch");
                StatusCode::InvalidArgument
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Copy the CPU pixel buffer of a Texture2D into a caller-provided buffer.
///
/// # Safety
///
/// `out_data` points to `buf_len` writable bytes, or `buf_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_runtime_texture_get_pixels(handle: u64, out_data: *mut u8, buf_len: i32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `out_data` as `buf_len` writable bytes.
        let out_data = match unsafe { out_slice(out_data, buf_len) } {
            Ok(out) => out,
            Err(err) => return report("out_data", err),
        };

        match with_world(|world| {
            let reg = world.resource::<RuntimeTextureRegistry>();
            let h: Handle<RuntimeTexture> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            match reg.get_pixels(h) {
                Some(pixels) => {
                    // A short buffer receives the leading bytes; the status stays Ok.
                    let _ = copy_truncating(out_data, pixels);
                    StatusCode::Ok
                }
                None => {
                    set_last_error("invalid texture handle");
                    StatusCode::InvalidArgument
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

#[cfg(test)]
#[path = "../tests/texture/pixels.rs"]
mod tests;
