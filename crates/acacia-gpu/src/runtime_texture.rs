use acacia_ecs::Resource;

use acacia_rhi::{BufferDataLayout, Extent3d, Handle, TextureDescriptor, TextureDimension, TextureUsages};

use crate::device::GpuDevice;
use crate::handle::GpuTextureId;
use crate::slot_map::SlotMap;
use crate::texture_format::TextureFormat;
use crate::texture_store::TextureStore;

/// Texture filtering mode.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureFilterMode {
    Point = 0,
    Bilinear = 1,
    Trilinear = 2,
}

impl TextureFilterMode {
    #[doc(hidden)]
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Point),
            1 => Some(Self::Bilinear),
            2 => Some(Self::Trilinear),
            _ => None,
        }
    }
}

/// A CPU-side runtime texture with an optional GPU backing texture.
pub struct RuntimeTexture {
    #[doc(hidden)]
    pub cpu_buffer: Vec<u8>,
    pub width: u32,
    pub height: u32,
    #[doc(hidden)]
    pub format: TextureFormat,
    #[doc(hidden)]
    pub filter_mode: TextureFilterMode,
    #[doc(hidden)]
    pub wrap_mode: acacia_core::TextureWrapMode,
    /// True when the CPU buffer has been modified but the GPU texture has not
    /// been updated yet.
    #[doc(hidden)]
    pub gpu_dirty: bool,
    /// GPU texture handle (created lazily on first `Apply`).
    #[doc(hidden)]
    pub gpu_texture: Option<GpuTextureId>,
}

/// Registry for runtime textures (Texture2D), backed by a generational slot map.
pub struct RuntimeTextureRegistry {
    textures: SlotMap<RuntimeTexture>,
}

impl Resource for RuntimeTextureRegistry {}

impl RuntimeTextureRegistry {
    pub fn new() -> Self {
        Self {
            textures: SlotMap::new("runtime_texture"),
        }
    }

    /// Create a new runtime texture with the given dimensions and format.
    /// Returns `None` if width or height is zero or the format is not supported
    /// for runtime textures.
    pub fn create(&mut self, width: u32, height: u32, format: TextureFormat) -> Option<Handle<RuntimeTexture>> {
        if width == 0 || height == 0 || !format.supports_runtime_texture() {
            return None;
        }
        let buf_size = (width as usize) * (height as usize) * format.bytes_per_pixel();
        let tex = RuntimeTexture {
            cpu_buffer: vec![0u8; buf_size],
            width,
            height,
            format,
            filter_mode: TextureFilterMode::Bilinear,
            wrap_mode: acacia_core::TextureWrapMode::Repeat,
            gpu_dirty: false,
            gpu_texture: None,
        };
        Some(self.textures.insert(tex))
    }

    /// Destroy a runtime texture, returning `true` if it existed.
    ///
    /// Returns `false` for GPU-backed textures. Use
    /// [`Self::destroy_with_gpu_texture`] when a `TextureStore` is available.
    pub fn destroy(&mut self, handle: Handle<RuntimeTexture>) -> bool {
        let Ok(texture) = self.textures.get(handle) else {
            return false;
        };
        if texture.gpu_texture.is_some() {
            return false;
        }
        self.textures.remove(handle).is_ok()
    }

    /// Destroy a runtime texture and its GPU backing texture, if any.
    pub fn destroy_with_gpu_texture(&mut self, handle: Handle<RuntimeTexture>, textures: &mut TextureStore) -> bool {
        let Ok(texture) = self.textures.remove(handle) else {
            return false;
        };
        if let Some(gpu_texture) = texture.gpu_texture {
            let _ = textures.destroy(gpu_texture);
        }
        true
    }

    /// Get an immutable reference to a runtime texture.
    pub fn get(&self, handle: Handle<RuntimeTexture>) -> Option<&RuntimeTexture> {
        self.textures.get(handle).ok()
    }

    /// Get a mutable reference to a runtime texture.
    pub fn get_mut(&mut self, handle: Handle<RuntimeTexture>) -> Option<&mut RuntimeTexture> {
        self.textures.get_mut(handle).ok()
    }

    /// Set a single pixel in the CPU buffer. Coordinates are clamped to texture
    /// bounds. Color components are `[0.0, 1.0]` for 8-bit formats and raw
    /// float values for float formats.
    #[allow(clippy::too_many_arguments)]
    pub fn set_pixel(
        &mut self,
        handle: Handle<RuntimeTexture>,
        x: u32,
        y: u32,
        r: f32,
        g: f32,
        b: f32,
        a: f32,
    ) -> bool {
        let tex = match self.textures.get_mut(handle) {
            Ok(t) => t,
            Err(_) => return false,
        };
        if x >= tex.width || y >= tex.height || !tex.format.supports_runtime_texture() {
            return false;
        }
        let bpp = tex.format.bytes_per_pixel();
        let offset = ((y as usize) * (tex.width as usize) + (x as usize)) * bpp;
        if !write_pixel(&mut tex.cpu_buffer[offset..offset + bpp], tex.format, r, g, b, a) {
            return false;
        }
        tex.gpu_dirty = true;
        true
    }

    /// Get a single pixel from the CPU buffer. Returns `None` if the handle is
    /// invalid or coordinates are out of bounds.
    pub fn get_pixel(&self, handle: Handle<RuntimeTexture>, x: u32, y: u32) -> Option<[f32; 4]> {
        let tex = self.textures.get(handle).ok()?;
        if x >= tex.width || y >= tex.height || !tex.format.supports_runtime_texture() {
            return None;
        }
        let bpp = tex.format.bytes_per_pixel();
        let offset = ((y as usize) * (tex.width as usize) + (x as usize)) * bpp;
        read_pixel(&tex.cpu_buffer[offset..offset + bpp], tex.format)
    }

    /// Replace the entire CPU buffer with raw pixel data. The data length must
    /// match `width * height * bytes_per_pixel`.
    pub fn set_pixels(&mut self, handle: Handle<RuntimeTexture>, data: &[u8]) -> bool {
        let tex = match self.textures.get_mut(handle) {
            Ok(t) => t,
            Err(_) => return false,
        };
        let expected = (tex.width as usize) * (tex.height as usize) * tex.format.bytes_per_pixel();
        if data.len() != expected {
            return false;
        }
        tex.cpu_buffer.copy_from_slice(data);
        tex.gpu_dirty = true;
        true
    }

    /// Get a reference to the raw CPU pixel buffer.
    pub fn get_pixels(&self, handle: Handle<RuntimeTexture>) -> Option<&[u8]> {
        let tex = self.textures.get(handle).ok()?;
        Some(&tex.cpu_buffer)
    }

    /// Ensure the runtime texture has an up-to-date GPU texture allocation.
    pub fn ensure_gpu_texture(
        &mut self,
        handle: Handle<RuntimeTexture>,
        gpu: &GpuDevice,
        textures: &mut TextureStore,
    ) -> Option<GpuTextureId> {
        let tex = self.textures.get_mut(handle).ok()?;
        let gpu_texture = match tex.gpu_texture {
            Some(gpu_texture) => gpu_texture,
            None => {
                let handle = textures.create(
                    gpu,
                    &TextureDescriptor::new(
                        Extent3d {
                            width: tex.width,
                            height: tex.height,
                            depth_or_array_layers: 1,
                        },
                        TextureDimension::D2,
                        tex.format.color_format(),
                        TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST | TextureUsages::COPY_SRC,
                    )
                    .with_label("runtime_texture"),
                );
                tex.gpu_texture = Some(handle);
                tex.gpu_dirty = true;
                handle
            }
        };

        if tex.gpu_dirty {
            textures
                .write(
                    gpu,
                    gpu_texture,
                    &tex.cpu_buffer,
                    BufferDataLayout {
                        offset: 0,
                        bytes_per_row: Some(tex.width * tex.format.bytes_per_pixel() as u32),
                        rows_per_image: Some(tex.height),
                    },
                    Extent3d {
                        width: tex.width,
                        height: tex.height,
                        depth_or_array_layers: 1,
                    },
                )
                .ok()?;
            tex.gpu_dirty = false;
        }

        Some(gpu_texture)
    }
}

impl Default for RuntimeTextureRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// Write a single pixel's RGBA f32 values into the buffer at the given offset.
fn write_pixel(buf: &mut [u8], format: TextureFormat, r: f32, g: f32, b: f32, a: f32) -> bool {
    match format {
        TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb => {
            buf[0] = (r.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            buf[1] = (g.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            buf[2] = (b.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            buf[3] = (a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            true
        }
        TextureFormat::Rg8Unorm => {
            buf[0] = (r.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            buf[1] = (g.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            true
        }
        TextureFormat::R8Unorm => {
            buf[0] = (r.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            true
        }
        TextureFormat::Rgba16Float => {
            let bytes_r = f16_to_bytes(r);
            let bytes_g = f16_to_bytes(g);
            let bytes_b = f16_to_bytes(b);
            let bytes_a = f16_to_bytes(a);
            buf[0..2].copy_from_slice(&bytes_r);
            buf[2..4].copy_from_slice(&bytes_g);
            buf[4..6].copy_from_slice(&bytes_b);
            buf[6..8].copy_from_slice(&bytes_a);
            true
        }
        TextureFormat::Rg16Float => {
            let bytes_r = f16_to_bytes(r);
            let bytes_g = f16_to_bytes(g);
            buf[0..2].copy_from_slice(&bytes_r);
            buf[2..4].copy_from_slice(&bytes_g);
            true
        }
        TextureFormat::R32Float => {
            buf[0..4].copy_from_slice(&r.to_le_bytes());
            true
        }
        TextureFormat::Rgba32Float | TextureFormat::Rg11B10Ufloat => false,
    }
}

/// Read a single pixel from the buffer and return as RGBA f32 values.
fn read_pixel(buf: &[u8], format: TextureFormat) -> Option<[f32; 4]> {
    match format {
        TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb => Some([
            buf[0] as f32 / 255.0,
            buf[1] as f32 / 255.0,
            buf[2] as f32 / 255.0,
            buf[3] as f32 / 255.0,
        ]),
        TextureFormat::Rg8Unorm => Some([buf[0] as f32 / 255.0, buf[1] as f32 / 255.0, 0.0, 1.0]),
        TextureFormat::R8Unorm => Some([buf[0] as f32 / 255.0, 0.0, 0.0, 1.0]),
        TextureFormat::Rgba16Float => Some([
            f16_from_bytes(&buf[0..2]),
            f16_from_bytes(&buf[2..4]),
            f16_from_bytes(&buf[4..6]),
            f16_from_bytes(&buf[6..8]),
        ]),
        TextureFormat::Rg16Float => Some([f16_from_bytes(&buf[0..2]), f16_from_bytes(&buf[2..4]), 0.0, 1.0]),
        TextureFormat::R32Float => Some([f32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]), 0.0, 0.0, 1.0]),
        TextureFormat::Rgba32Float | TextureFormat::Rg11B10Ufloat => None,
    }
}

/// Minimal f32 -> f16 conversion (IEEE 754 half-precision).
fn f16_to_bytes(v: f32) -> [u8; 2] {
    let bits = v.to_bits();
    let sign = (bits >> 16) & 0x8000;
    let exp = ((bits >> 23) & 0xFF) as i32;
    let mantissa = bits & 0x007F_FFFF;

    let h = if exp == 255 {
        // Inf / NaN
        sign | 0x7C00 | if mantissa != 0 { 0x0200 } else { 0 }
    } else if exp > 142 {
        // Overflow -> Inf
        sign | 0x7C00
    } else if exp < 113 {
        // Underflow -> zero (no denorm handling for simplicity)
        sign
    } else {
        let new_exp = ((exp - 127 + 15) as u32) << 10;
        let new_mantissa = mantissa >> 13;
        sign | new_exp | new_mantissa
    };
    (h as u16).to_le_bytes()
}

/// Minimal f16 -> f32 conversion.
fn f16_from_bytes(bytes: &[u8]) -> f32 {
    let h = u16::from_le_bytes([bytes[0], bytes[1]]);
    let sign = ((h >> 15) & 1) as u32;
    let exp = ((h >> 10) & 0x1F) as u32;
    let mantissa = (h & 0x03FF) as u32;

    let bits = if exp == 0 {
        if mantissa == 0 {
            sign << 31
        } else {
            // Denormalized: convert to normalized f32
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
        // Inf / NaN
        (sign << 31) | 0x7F80_0000 | (mantissa << 13)
    } else {
        let new_exp = exp as i32 - 15 + 127;
        (sign << 31) | ((new_exp as u32) << 23) | (mantissa << 13)
    };
    f32::from_bits(bits)
}

#[cfg(test)]
#[path = "tests/runtime_texture/mod.rs"]
mod tests;
