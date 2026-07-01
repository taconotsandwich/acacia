use acacia_ecs::World;
use acacia_gpu::handle::Handle;
use acacia_gpu::render_texture::{RenderTexture, RenderTextureFormat, RenderTextureRegistry};
use acacia_gpu::runtime_texture::{
    FilterMode, RuntimeTexture, RuntimeTextureFormat, Tex2DRegistry, TextureWrapMode,
};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;

// ---------------------------------------------------------------------------
// Texture2D FFI
// ---------------------------------------------------------------------------

struct RemovedTextureGpuResources {
    world: *mut World,
    gpu: Option<GpuDevice>,
    texture_store: Option<TextureStore>,
}

impl RemovedTextureGpuResources {
    fn take(world: &mut World, include_gpu: bool) -> Self {
        let gpu = if include_gpu {
            world.remove_resource::<GpuDevice>()
        } else {
            None
        };
        let texture_store = world.remove_resource::<TextureStore>();
        Self {
            world,
            gpu,
            texture_store,
        }
    }
}

impl Drop for RemovedTextureGpuResources {
    fn drop(&mut self) {
        // SAFETY: created from the unique `&mut World` supplied by the FFI
        // world callback and dropped before that callback returns.
        let world = unsafe { &mut *self.world };
        if let Some(gpu) = self.gpu.take() {
            world.insert_resource(gpu);
        }
        if let Some(texture_store) = self.texture_store.take() {
            world.insert_resource(texture_store);
        }
    }
}

/// Create a new runtime Texture2D.
///
/// # Safety
///
/// `out_handle` must be a valid, writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_texture2d_create(
    width: u32,
    height: u32,
    format: u8,
    out_handle: *mut u64,
) -> StatusCode {
    if out_handle.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let fmt = match RuntimeTextureFormat::from_u8(format) {
        Some(f) => f,
        None => {
            set_last_error("invalid texture format");
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| {
        let reg = world.resource_mut::<Tex2DRegistry>();
        match reg.create(width, height, fmt) {
            Some(handle) => {
                unsafe { *out_handle = handle.to_bits() };
                StatusCode::Ok
            }
            None => {
                set_last_error("width and height must be non-zero");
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

/// Destroy a runtime Texture2D.
#[no_mangle]
pub extern "C" fn acacia_texture2d_destroy(handle: u64) -> StatusCode {
    match with_world_mut(|world| {
        let h: Handle<RuntimeTexture> = unsafe { Handle::from_bits(handle) };
        let mut gpu_resources = RemovedTextureGpuResources::take(world, false);
        let destroyed = {
            let reg = world.resource_mut::<Tex2DRegistry>();
            if let Some(texture_store) = gpu_resources.texture_store.as_mut() {
                reg.destroy_with_gpu_texture(h, texture_store)
            } else {
                reg.destroy(h)
            }
        };
        if destroyed {
            StatusCode::Ok
        } else {
            set_last_error("invalid texture handle");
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

/// Set a single pixel on a runtime Texture2D (CPU buffer).
///
/// # Safety
///
/// The world pointer must be set.
#[no_mangle]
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
#[no_mangle]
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
#[no_mangle]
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
#[no_mangle]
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

/// Upload the texture to the GPU when GPU resources are available.
#[no_mangle]
pub extern "C" fn acacia_texture2d_apply(handle: u64, _update_mipmaps: u8) -> StatusCode {
    match with_world_mut(|world| {
        let h: Handle<RuntimeTexture> = unsafe { Handle::from_bits(handle) };
        let mut gpu_resources = RemovedTextureGpuResources::take(world, true);
        {
            let reg = world.resource_mut::<Tex2DRegistry>();
            if let (Some(gpu), Some(texture_store)) = (
                gpu_resources.gpu.as_ref(),
                gpu_resources.texture_store.as_mut(),
            ) {
                if reg.ensure_gpu_texture(h, gpu, texture_store).is_some() {
                    StatusCode::Ok
                } else {
                    set_last_error("invalid texture handle or GPU upload failed");
                    StatusCode::InvalidArgument
                }
            } else {
                match reg.get_mut(h) {
                    Some(tex) => {
                        tex.gpu_dirty = true;
                        StatusCode::Ok
                    }
                    None => {
                        set_last_error("invalid texture handle");
                        StatusCode::InvalidArgument
                    }
                }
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

/// Get the width of a Texture2D.
///
/// # Safety
///
/// `out` must be a valid, writable pointer.
#[no_mangle]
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
#[no_mangle]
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
#[no_mangle]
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
#[no_mangle]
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

// ---------------------------------------------------------------------------
// RenderTexture FFI
// ---------------------------------------------------------------------------

/// Create a new RenderTexture.
///
/// # Safety
///
/// `out_handle` must be a valid, writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_render_texture_create(
    width: u32,
    height: u32,
    format: u8,
    out_handle: *mut u64,
) -> StatusCode {
    if out_handle.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    let fmt = match RenderTextureFormat::from_u8(format) {
        Some(f) => f,
        None => {
            set_last_error("invalid render texture format");
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| {
        let mut gpu_resources = RemovedTextureGpuResources::take(world, true);
        let reg = world.resource_mut::<RenderTextureRegistry>();
        let created = if let (Some(gpu), Some(texture_store)) = (
            gpu_resources.gpu.as_ref(),
            gpu_resources.texture_store.as_mut(),
        ) {
            reg.create_with_gpu(width, height, fmt, gpu, texture_store)
        } else {
            reg.create(width, height, fmt)
        };
        match created {
            Some(handle) => {
                unsafe { *out_handle = handle.to_bits() };
                StatusCode::Ok
            }
            None => {
                set_last_error("width and height must be non-zero");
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

/// Destroy a RenderTexture.
#[no_mangle]
pub extern "C" fn acacia_render_texture_destroy(handle: u64) -> StatusCode {
    match with_world_mut(|world| {
        let mut gpu_resources = RemovedTextureGpuResources::take(world, false);
        let reg = world.resource_mut::<RenderTextureRegistry>();
        let h: Handle<RenderTexture> = unsafe { Handle::from_bits(handle) };
        let destroyed = if let Some(texture_store) = gpu_resources.texture_store.as_mut() {
            reg.destroy_with_gpu_textures(h, texture_store)
        } else {
            reg.destroy(h)
        };
        if destroyed {
            StatusCode::Ok
        } else {
            set_last_error("invalid render texture handle");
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

/// Get the width of a RenderTexture.
///
/// # Safety
///
/// `out` must be a valid, writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_render_texture_get_width(handle: u64, out: *mut u32) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let reg = world.resource::<RenderTextureRegistry>();
        let h: Handle<RenderTexture> = unsafe { Handle::from_bits(handle) };
        match reg.get(h) {
            Some(rt) => {
                unsafe { *out = rt.width };
                StatusCode::Ok
            }
            None => {
                set_last_error("invalid render texture handle");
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

/// Get the height of a RenderTexture.
///
/// # Safety
///
/// `out` must be a valid, writable pointer.
#[no_mangle]
pub unsafe extern "C" fn acacia_render_texture_get_height(
    handle: u64,
    out: *mut u32,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null output pointer");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| {
        let reg = world.resource::<RenderTextureRegistry>();
        let h: Handle<RenderTexture> = unsafe { Handle::from_bits(handle) };
        match reg.get(h) {
            Some(rt) => {
                unsafe { *out = rt.height };
                StatusCode::Ok
            }
            None => {
                set_last_error("invalid render texture handle");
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

mod graphics;
pub use graphics::acacia_graphics_blit;
