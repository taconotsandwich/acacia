use acacia_core::TextureWrapMode;
use acacia_gpu::runtime_texture::{RuntimeTexture, RuntimeTextureRegistry, TextureFilterMode};
use acacia_rhi::Handle;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::report;

/// Get the width of a Texture2D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_texture_get_width(handle: u64, out: Out<'_, u32>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match with_world(|world| {
            let reg = world.resource::<RuntimeTextureRegistry>();
            let h: Handle<RuntimeTexture> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            match reg.get(h) {
                Some(tex) => {
                    out.write(tex.width);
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

/// Get the height of a Texture2D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_texture_get_height(handle: u64, out: Out<'_, u32>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match with_world(|world| {
            let reg = world.resource::<RuntimeTextureRegistry>();
            let h: Handle<RuntimeTexture> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            match reg.get(h) {
                Some(tex) => {
                    out.write(tex.height);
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

/// Set the filter mode of a Texture2D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_texture_set_filter_mode(handle: u64, mode: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let filter = match TextureFilterMode::from_u8(mode) {
            Some(f) => f,
            None => {
                set_last_error("invalid filter mode");
                return StatusCode::InvalidArgument;
            }
        };
        match with_world_mut(|world| {
            let reg = world.resource_mut::<RuntimeTextureRegistry>();
            let h: Handle<RuntimeTexture> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            match reg.get_mut(h) {
                Some(tex) => {
                    tex.filter_mode = filter;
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

/// Set the wrap mode of a Texture2D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_runtime_texture_set_wrap_mode(handle: u64, mode: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let wrap = match TextureWrapMode::from_u8(mode) {
            Some(w) => w,
            None => {
                set_last_error("invalid wrap mode");
                return StatusCode::InvalidArgument;
            }
        };
        match with_world_mut(|world| {
            let reg = world.resource_mut::<RuntimeTextureRegistry>();
            let h: Handle<RuntimeTexture> = Handle::from_bits(handle).unwrap_or(Handle::PLACEHOLDER);
            match reg.get_mut(h) {
                Some(tex) => {
                    tex.wrap_mode = wrap;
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
