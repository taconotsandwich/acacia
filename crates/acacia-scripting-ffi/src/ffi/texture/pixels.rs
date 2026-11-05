use acacia_gpu::handle::Handle;
use acacia_gpu::runtime_texture::{RuntimeTexture, Tex2DRegistry};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};

/// Set a single pixel on a runtime Texture2D (CPU buffer).
///
/// # Safety
///
/// The world pointer must be set.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_texture2d_set_pixel(
    handle: u64,
    x: i32,
    y: i32,
    r: f32,
    g: f32,
    b: f32,
    a: f32,
) -> StatusCode {
    if x < 0 || y < 0 {
        set_last_error("pixel coordinates must be non-negative");
        return StatusCode::InvalidArgument;
    }
    match with_world_mut(|world| {
        let reg = world.resource_mut::<Tex2DRegistry>();
        let h: Handle<RuntimeTexture> = unsafe { Handle::from_bits(handle) };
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
}

/// Get a single pixel from a runtime Texture2D (CPU buffer).
///
/// # Safety
///
/// `out_r`, `out_g`, `out_b`, `out_a` must be valid, writable pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_texture2d_get_pixel(
    handle: u64,
    x: i32,
    y: i32,
    out_r: *mut f32,
    out_g: *mut f32,
    out_b: *mut f32,
    out_a: *mut f32,
) -> StatusCode {
    if out_r.is_null() || out_g.is_null() || out_b.is_null() || out_a.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    if x < 0 || y < 0 {
        set_last_error("pixel coordinates must be non-negative");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let reg = world.resource::<Tex2DRegistry>();
        let h: Handle<RuntimeTexture> = unsafe { Handle::from_bits(handle) };
        match reg.get_pixel(h, x as u32, y as u32) {
            Some(px) => {
                unsafe {
                    *out_r = px[0];
                    *out_g = px[1];
                    *out_b = px[2];
                    *out_a = px[3];
                }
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
}

/// Replace the entire CPU pixel buffer of a Texture2D.
///
/// # Safety
///
/// `data` must point to at least `len` readable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_texture2d_set_pixels(
    handle: u64,
    data: *const u8,
    len: i32,
) -> StatusCode {
    if data.is_null() || len < 0 {
        set_last_error("null data pointer or negative length");
        return StatusCode::InvalidArgument;
    }
    let slice = unsafe { std::slice::from_raw_parts(data, len as usize) };

    match with_world_mut(|world| {
        let reg = world.resource_mut::<Tex2DRegistry>();
        let h: Handle<RuntimeTexture> = unsafe { Handle::from_bits(handle) };
        if reg.set_pixels(h, slice) {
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
}

/// Copy the CPU pixel buffer of a Texture2D into a caller-provided buffer.
///
/// # Safety
///
/// `out_data` must point to at least `buf_len` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_texture2d_get_pixels(
    handle: u64,
    out_data: *mut u8,
    buf_len: i32,
) -> StatusCode {
    if out_data.is_null() || buf_len < 0 {
        set_last_error("null output pointer or negative length");
        return StatusCode::InvalidArgument;
    }

    match with_world(|world| {
        let reg = world.resource::<Tex2DRegistry>();
        let h: Handle<RuntimeTexture> = unsafe { Handle::from_bits(handle) };
        match reg.get_pixels(h) {
            Some(pixels) => {
                let copy_len = pixels.len().min(buf_len as usize);
                unsafe {
                    std::ptr::copy_nonoverlapping(pixels.as_ptr(), out_data, copy_len);
                }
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
