use acacia_gpu::handle::Handle;
use acacia_gpu::runtime_texture::{FilterMode, RuntimeTexture, Tex2DRegistry, TextureWrapMode};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;

/// Get the width of a Texture2D.
///
/// # Safety
///
/// `out` must be a valid, writable pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_texture2d_get_width(handle: u64, out: *mut u32) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let reg = world.resource::<Tex2DRegistry>();
        let h: Handle<RuntimeTexture> = unsafe { Handle::from_bits(handle) };
        match reg.get(h) {
            Some(tex) => {
                unsafe { *out = tex.width };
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
}

/// Get the height of a Texture2D.
///
/// # Safety
///
/// `out` must be a valid, writable pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_texture2d_get_height(handle: u64, out: *mut u32) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let reg = world.resource::<Tex2DRegistry>();
        let h: Handle<RuntimeTexture> = unsafe { Handle::from_bits(handle) };
        match reg.get(h) {
            Some(tex) => {
                unsafe { *out = tex.height };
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
}

/// Set the filter mode of a Texture2D.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_texture2d_set_filter_mode(handle: u64, mode: u8) -> StatusCode {
    let filter = match FilterMode::from_u8(mode) {
        Some(f) => f,
        None => {
            set_last_error("invalid filter mode");
            return StatusCode::InvalidArgument;
        }
    };
    match with_world_mut(|world| {
        let reg = world.resource_mut::<Tex2DRegistry>();
        let h: Handle<RuntimeTexture> = unsafe { Handle::from_bits(handle) };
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
}

/// Set the wrap mode of a Texture2D.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_texture2d_set_wrap_mode(handle: u64, mode: u8) -> StatusCode {
    let wrap = match TextureWrapMode::from_u8(mode) {
        Some(w) => w,
        None => {
            set_last_error("invalid wrap mode");
            return StatusCode::InvalidArgument;
        }
    };
    match with_world_mut(|world| {
        let reg = world.resource_mut::<Tex2DRegistry>();
        let h: Handle<RuntimeTexture> = unsafe { Handle::from_bits(handle) };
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
}
