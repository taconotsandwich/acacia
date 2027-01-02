use acacia_core::Vector4;
use acacia_ffi_abi::{ArgError, Out, copy_truncating, out_slice, slice};
use acacia_gpu::RuntimeTextureError;
use acacia_scripting_core::{StatusCode, report};

use super::{live_handle, read_textures, write_textures};
use crate::rendering_error::{rendering_call, status_of};

/// The coordinates of a pixel C# names, refused when either is negative.
fn pixel(x: i32, y: i32) -> Result<(u32, u32), RuntimeTextureError> {
    match (u32::try_from(x), u32::try_from(y)) {
        (Ok(x), Ok(y)) => Ok((x, y)),
        _ => Err(RuntimeTextureError::PixelOutOfBounds {
            x: x.cast_unsigned(),
            y: y.cast_unsigned(),
        }),
    }
}

/// Set a single pixel on a runtime Texture2D (CPU buffer) to the channels a
/// shader reads from it.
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
    rendering_call(|| {
        status_of(write_textures(|textures| {
            let (x, y) = pixel(x, y)?;
            textures.set_pixel(live_handle(handle), x, y, Vector4::new(r, g, b, a))
        }))
    })
}

/// Get the channels a shader reads from a single pixel of a runtime Texture2D
/// (CPU buffer).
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
    rendering_call(|| {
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
        status_of(read_textures(|textures| {
            let (x, y) = pixel(x, y)?;
            let value = textures.get_pixel(live_handle(handle), x, y)?;
            out_r.write(value.x);
            out_g.write(value.y);
            out_b.write(value.z);
            out_a.write(value.w);
            Ok(())
        }))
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
    rendering_call(|| {
        // SAFETY: C# passes `data` as `len` readable bytes.
        let data = match unsafe { slice(data, len) } {
            Ok(data) => data,
            Err(err) => return report("data", err),
        };
        status_of(write_textures(|textures| {
            textures.set_pixels(live_handle(handle), data)
        }))
    })
}

/// Copy the CPU pixel buffer of a Texture2D into `out_data` and write how many
/// bytes the buffer holds into `out_len`. A short `out_data` receives the
/// leading bytes.
///
/// # Safety
///
/// `out_data` points to `buf_len` writable bytes, or `buf_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_runtime_texture_get_pixels(
    handle: u64,
    out_data: *mut u8,
    buf_len: i32,
    out_len: Out<'_, i32>,
) -> StatusCode {
    rendering_call(|| {
        if out_len.is_null() {
            return report("out_len", ArgError::Null { len: None });
        }
        // SAFETY: C# passes `out_data` as `buf_len` writable bytes.
        let out_data = match unsafe { out_slice(out_data, buf_len) } {
            Ok(out) => out,
            Err(err) => return report("out_data", err),
        };
        status_of(read_textures(|textures| {
            let pixels = textures
                .get_pixels(live_handle(handle))
                .ok_or(RuntimeTextureError::InvalidHandle)?;
            let _ = copy_truncating(out_data, pixels);
            out_len.write(i32::try_from(pixels.len()).unwrap_or(i32::MAX));
            Ok(())
        }))
    })
}

#[cfg(test)]
#[path = "../tests/texture/pixels.rs"]
mod tests;
