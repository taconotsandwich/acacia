use acacia_core::engine::{filter_mode_from_u8, texture_wrap_mode_from_u8};
use acacia_ffi_abi::{ArgError, Out};
use acacia_gpu::RuntimeTextureError;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report};

use super::{live_handle, read_textures, write_textures};
use crate::rendering_error::{rendering_call, status_of};

/// Get the width of a Texture2D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_texture_get_width(handle: u64, out: Out<'_, u32>) -> StatusCode {
    rendering_call(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        status_of(read_textures(|textures| {
            let texture = textures
                .get(live_handle(handle))
                .ok_or(RuntimeTextureError::InvalidHandle)?;
            out.write(texture.width);
            Ok(())
        }))
    })
}

/// Get the height of a Texture2D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_texture_get_height(handle: u64, out: Out<'_, u32>) -> StatusCode {
    rendering_call(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        status_of(read_textures(|textures| {
            let texture = textures
                .get(live_handle(handle))
                .ok_or(RuntimeTextureError::InvalidHandle)?;
            out.write(texture.height);
            Ok(())
        }))
    })
}

/// Set the filter mode of a Texture2D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_texture_set_filter_mode(handle: u64, mode: u8) -> StatusCode {
    rendering_call(|| {
        let Some(mode) = filter_mode_from_u8(mode) else {
            set_last_error("invalid filter mode");
            return StatusCode::InvalidArgument;
        };
        status_of(write_textures(|textures| {
            let texture = textures
                .get_mut(live_handle(handle))
                .ok_or(RuntimeTextureError::InvalidHandle)?;
            texture.filter_mode = mode;
            Ok(())
        }))
    })
}

/// Set the wrap mode of a Texture2D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_texture_set_wrap_mode(handle: u64, mode: u8) -> StatusCode {
    rendering_call(|| {
        let Some(mode) = texture_wrap_mode_from_u8(mode) else {
            set_last_error("invalid wrap mode");
            return StatusCode::InvalidArgument;
        };
        status_of(write_textures(|textures| {
            let texture = textures
                .get_mut(live_handle(handle))
                .ok_or(RuntimeTextureError::InvalidHandle)?;
            texture.wrap_mode = mode;
            Ok(())
        }))
    })
}
