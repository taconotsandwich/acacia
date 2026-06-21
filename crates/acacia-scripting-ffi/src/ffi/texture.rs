use acacia_ecs::World;
use acacia_gpu::handle::Handle;
use acacia_gpu::render_texture::{RenderTexture, RenderTextureFormat, RenderTextureRegistry};
use acacia_gpu::runtime_texture::{
    FilterMode, RuntimeTexture, RuntimeTextureFormat, Tex2DRegistry, TextureWrapMode,
};
use acacia_gpu::{Extent3d, GpuDevice, TexelCopyBufferLayout, TextureFormat, TextureStore};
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

// ---------------------------------------------------------------------------
// Graphics FFI
// ---------------------------------------------------------------------------

/// Blit (copy) a source runtime texture to a destination render texture.
#[no_mangle]
pub extern "C" fn acacia_graphics_blit(src: u64, dst: u64) -> StatusCode {
    match with_world_mut(|world| blit_texture_to_render_texture(world, src, dst)) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

fn blit_texture_to_render_texture(world: &mut World, src: u64, dst: u64) -> StatusCode {
    let src_handle: Handle<RuntimeTexture> = unsafe { Handle::from_bits(src) };
    let dst_handle: Handle<RenderTexture> = unsafe { Handle::from_bits(dst) };
    let (src_width, src_height, src_format, src_pixels) = {
        let textures = world.resource::<Tex2DRegistry>();
        let Some(texture) = textures.get(src_handle) else {
            set_last_error("invalid source texture handle");
            return StatusCode::InvalidArgument;
        };
        (
            texture.width,
            texture.height,
            texture.format,
            texture.cpu_buffer.clone(),
        )
    };

    let mut gpu_resources = RemovedTextureGpuResources::take(world, true);
    let (Some(gpu), Some(texture_store)) = (
        gpu_resources.gpu.as_ref(),
        gpu_resources.texture_store.as_mut(),
    ) else {
        set_last_error("graphics blit requires GPU resources");
        return StatusCode::InternalError;
    };

    let target = {
        let render_textures = world.resource_mut::<RenderTextureRegistry>();
        let Some(target) = render_textures.ensure_gpu_target(dst_handle, gpu, texture_store) else {
            set_last_error("invalid destination render texture handle");
            return StatusCode::InvalidArgument;
        };
        target
    };

    let Some((target_pixels, bytes_per_pixel)) = build_blit_pixels(
        &src_pixels,
        src_width,
        src_height,
        src_format,
        target.width,
        target.height,
        target.format,
    ) else {
        set_last_error("unsupported graphics blit texture format");
        return StatusCode::InvalidArgument;
    };

    let write_result = texture_store.write(
        gpu,
        target.color_texture,
        &target_pixels,
        TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(target.width * bytes_per_pixel),
            rows_per_image: Some(target.height),
        },
        Extent3d {
            width: target.width,
            height: target.height,
            depth_or_array_layers: 1,
        },
    );

    match write_result {
        Ok(()) => StatusCode::Ok,
        Err(err) => {
            set_last_error(&format!("graphics blit upload failed: {err}"));
            StatusCode::InternalError
        }
    }
}

fn build_blit_pixels(
    src_pixels: &[u8],
    src_width: u32,
    src_height: u32,
    src_format: RuntimeTextureFormat,
    dst_width: u32,
    dst_height: u32,
    dst_format: TextureFormat,
) -> Option<(Vec<u8>, u32)> {
    if src_width == 0 || src_height == 0 || dst_width == 0 || dst_height == 0 {
        return None;
    }

    let bytes_per_pixel = blit_target_bytes_per_pixel(dst_format)?;
    let mut dst_pixels =
        vec![0u8; dst_width as usize * dst_height as usize * bytes_per_pixel as usize];
    for y in 0..dst_height {
        let src_y = (y as u64 * src_height as u64 / dst_height as u64) as u32;
        for x in 0..dst_width {
            let src_x = (x as u64 * src_width as u64 / dst_width as u64) as u32;
            let rgba = read_runtime_texture_pixel(
                src_pixels,
                src_width,
                src_height,
                src_format,
                src_x.min(src_width - 1),
                src_y.min(src_height - 1),
            )?;
            let dst_offset =
                ((y as usize * dst_width as usize) + x as usize) * bytes_per_pixel as usize;
            write_blit_target_pixel(
                &mut dst_pixels[dst_offset..dst_offset + bytes_per_pixel as usize],
                dst_format,
                rgba,
            )?;
        }
    }

    Some((dst_pixels, bytes_per_pixel))
}

fn blit_target_bytes_per_pixel(format: TextureFormat) -> Option<u32> {
    match format {
        TextureFormat::Rgba8Unorm
        | TextureFormat::Rgba8UnormSrgb
        | TextureFormat::Bgra8Unorm
        | TextureFormat::Bgra8UnormSrgb
        | TextureFormat::R32Float => Some(4),
        TextureFormat::Rgba16Float => Some(8),
        _ => None,
    }
}

fn read_runtime_texture_pixel(
    pixels: &[u8],
    width: u32,
    height: u32,
    format: RuntimeTextureFormat,
    x: u32,
    y: u32,
) -> Option<[f32; 4]> {
    if x >= width || y >= height {
        return None;
    }
    let bpp = format.bytes_per_pixel();
    let offset = ((y as usize * width as usize) + x as usize) * bpp;
    let pixel = pixels.get(offset..offset + bpp)?;
    Some(match format {
        RuntimeTextureFormat::RGBA8 | RuntimeTextureFormat::RGBA8Srgb => [
            pixel[0] as f32 / 255.0,
            pixel[1] as f32 / 255.0,
            pixel[2] as f32 / 255.0,
            pixel[3] as f32 / 255.0,
        ],
        RuntimeTextureFormat::RGB8 => [
            pixel[0] as f32 / 255.0,
            pixel[1] as f32 / 255.0,
            pixel[2] as f32 / 255.0,
            1.0,
        ],
        RuntimeTextureFormat::RG8 => [pixel[0] as f32 / 255.0, pixel[1] as f32 / 255.0, 0.0, 1.0],
        RuntimeTextureFormat::R8 => [pixel[0] as f32 / 255.0, 0.0, 0.0, 1.0],
        RuntimeTextureFormat::RGBA16F => [
            f16_from_le_bytes(pixel[0], pixel[1]),
            f16_from_le_bytes(pixel[2], pixel[3]),
            f16_from_le_bytes(pixel[4], pixel[5]),
            f16_from_le_bytes(pixel[6], pixel[7]),
        ],
        RuntimeTextureFormat::RG16F => [
            f16_from_le_bytes(pixel[0], pixel[1]),
            f16_from_le_bytes(pixel[2], pixel[3]),
            0.0,
            1.0,
        ],
        RuntimeTextureFormat::R32F => [
            f32::from_le_bytes([pixel[0], pixel[1], pixel[2], pixel[3]]),
            0.0,
            0.0,
            1.0,
        ],
    })
}

fn write_blit_target_pixel(pixel: &mut [u8], format: TextureFormat, rgba: [f32; 4]) -> Option<()> {
    match format {
        TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb => {
            pixel[0] = to_unorm8(rgba[0]);
            pixel[1] = to_unorm8(rgba[1]);
            pixel[2] = to_unorm8(rgba[2]);
            pixel[3] = to_unorm8(rgba[3]);
            Some(())
        }
        TextureFormat::Bgra8Unorm | TextureFormat::Bgra8UnormSrgb => {
            pixel[0] = to_unorm8(rgba[2]);
            pixel[1] = to_unorm8(rgba[1]);
            pixel[2] = to_unorm8(rgba[0]);
            pixel[3] = to_unorm8(rgba[3]);
            Some(())
        }
        TextureFormat::Rgba16Float => {
            pixel[0..2].copy_from_slice(&f32_to_f16_le_bytes(rgba[0]));
            pixel[2..4].copy_from_slice(&f32_to_f16_le_bytes(rgba[1]));
            pixel[4..6].copy_from_slice(&f32_to_f16_le_bytes(rgba[2]));
            pixel[6..8].copy_from_slice(&f32_to_f16_le_bytes(rgba[3]));
            Some(())
        }
        TextureFormat::R32Float => {
            pixel[0..4].copy_from_slice(&rgba[0].to_le_bytes());
            Some(())
        }
        _ => None,
    }
}

fn to_unorm8(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

fn f32_to_f16_le_bytes(value: f32) -> [u8; 2] {
    let bits = value.to_bits();
    let sign = (bits >> 16) & 0x8000;
    let exp = ((bits >> 23) & 0xFF) as i32;
    let mantissa = bits & 0x007F_FFFF;

    let half = if exp == 255 {
        sign | 0x7C00 | if mantissa != 0 { 0x0200 } else { 0 }
    } else if exp > 142 {
        sign | 0x7C00
    } else if exp < 113 {
        sign
    } else {
        let new_exp = ((exp - 127 + 15) as u32) << 10;
        let new_mantissa = mantissa >> 13;
        sign | new_exp | new_mantissa
    };
    (half as u16).to_le_bytes()
}

fn f16_from_le_bytes(lo: u8, hi: u8) -> f32 {
    let half = u16::from_le_bytes([lo, hi]);
    let sign = ((half >> 15) & 1) as u32;
    let exp = ((half >> 10) & 0x1F) as u32;
    let mantissa = (half & 0x03FF) as u32;

    let bits = if exp == 0 {
        if mantissa == 0 {
            sign << 31
        } else {
            let mut m = mantissa;
            let mut e: i32 = -14 + 127;
            while m & 0x0400 == 0 {
                m <<= 1;
                e -= 1;
            }
            m &= 0x03FF;
            (sign << 31) | ((e as u32) << 23) | (m << 13)
        }
    } else if exp == 31 {
        (sign << 31) | 0x7F80_0000 | (mantissa << 13)
    } else {
        let new_exp = exp as i32 - 15 + 127;
        (sign << 31) | ((new_exp as u32) << 23) | (mantissa << 13)
    };
    f32::from_bits(bits)
}
