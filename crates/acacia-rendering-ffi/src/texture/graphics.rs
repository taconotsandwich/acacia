use acacia_ecs::World;
use acacia_gpu::TextureFormat as GpuTextureFormat;
use acacia_gpu::render_texture::{RenderTextureEntry, RenderTextureRegistry};
use acacia_gpu::runtime_texture::{RuntimeTextureEntry, RuntimeTextureRegistry};
use acacia_rhi::Handle;
use acacia_rhi::{BufferDataLayout, Extent3d, TextureFormat};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;

use crate::gpu_resources::{GpuResourcesMask, RemovedGpuResources};

/// Blit (copy) a source runtime texture to a destination render texture.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_graphics_blit(src: u64, dst: u64) -> StatusCode {
    acacia_ffi_abi::guard(
        || match with_world_mut(|world| blit_texture_to_render_texture(world, src, dst)) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        },
    )
}

fn blit_texture_to_render_texture(world: &mut World, src: u64, dst: u64) -> StatusCode {
    let src_handle: Handle<RuntimeTextureEntry> = Handle::from_bits(src).unwrap_or(Handle::PLACEHOLDER);
    let dst_handle: Handle<RenderTextureEntry> = Handle::from_bits(dst).unwrap_or(Handle::PLACEHOLDER);
    let (src_width, src_height, src_format, src_pixels) = {
        let textures = world.resource::<RuntimeTextureRegistry>();
        let Some(texture) = textures.get(src_handle) else {
            set_last_error("invalid source texture handle");
            return StatusCode::InvalidArgument;
        };
        (
            texture.width,
            texture.height,
            texture.format,
            acacia_gpu::engine::RuntimeTextureState::of(texture).cpu_buffer.clone(),
        )
    };

    let mut gpu_resources =
        RemovedGpuResources::take(world, GpuResourcesMask::new().with_textures(true).with_gpu(true));
    let world = &mut *gpu_resources.world;
    let (Some(gpu), Some(texture_store)) = (gpu_resources.gpu.as_ref(), gpu_resources.textures.as_mut()) else {
        set_last_error("graphics blit requires GPU resources");
        return StatusCode::InternalError;
    };

    let target = {
        let mut render_textures = world.resource_mut::<RenderTextureRegistry>();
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
        BufferDataLayout {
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
    src_format: GpuTextureFormat,
    dst_width: u32,
    dst_height: u32,
    dst_format: TextureFormat,
) -> Option<(Vec<u8>, u32)> {
    if src_width == 0 || src_height == 0 || dst_width == 0 || dst_height == 0 {
        return None;
    }

    let bytes_per_pixel = blit_target_bytes_per_pixel(dst_format)?;
    let mut dst_pixels = vec![0u8; dst_width as usize * dst_height as usize * bytes_per_pixel as usize];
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
            let dst_offset = ((y as usize * dst_width as usize) + x as usize) * bytes_per_pixel as usize;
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
    format: GpuTextureFormat,
    x: u32,
    y: u32,
) -> Option<[f32; 4]> {
    if x >= width || y >= height {
        return None;
    }
    let bpp = format.bytes_per_pixel();
    let offset = ((y as usize * width as usize) + x as usize) * bpp;
    let pixel = pixels.get(offset..offset + bpp)?;
    match format {
        GpuTextureFormat::Rgba8Unorm | GpuTextureFormat::Rgba8UnormSrgb => Some([
            pixel[0] as f32 / 255.0,
            pixel[1] as f32 / 255.0,
            pixel[2] as f32 / 255.0,
            pixel[3] as f32 / 255.0,
        ]),
        GpuTextureFormat::Rg8Unorm => Some([pixel[0] as f32 / 255.0, pixel[1] as f32 / 255.0, 0.0, 1.0]),
        GpuTextureFormat::R8Unorm => Some([pixel[0] as f32 / 255.0, 0.0, 0.0, 1.0]),
        GpuTextureFormat::Rgba16Float => Some([
            f16_from_le_bytes(pixel[0], pixel[1]),
            f16_from_le_bytes(pixel[2], pixel[3]),
            f16_from_le_bytes(pixel[4], pixel[5]),
            f16_from_le_bytes(pixel[6], pixel[7]),
        ]),
        GpuTextureFormat::Rg16Float => Some([
            f16_from_le_bytes(pixel[0], pixel[1]),
            f16_from_le_bytes(pixel[2], pixel[3]),
            0.0,
            1.0,
        ]),
        GpuTextureFormat::R32Float => Some([
            f32::from_le_bytes([pixel[0], pixel[1], pixel[2], pixel[3]]),
            0.0,
            0.0,
            1.0,
        ]),
        GpuTextureFormat::Rgba32Float
        | GpuTextureFormat::Rg11B10Ufloat
        | GpuTextureFormat::Depth32Float
        | GpuTextureFormat::Depth24Plus
        | GpuTextureFormat::Depth24PlusStencil8 => None,
    }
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

#[cfg(test)]
#[path = "../tests/texture/graphics.rs"]
mod tests;
