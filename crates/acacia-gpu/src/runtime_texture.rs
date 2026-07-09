use acacia_ecs::Resource;

use crate::device::GpuDevice;
use crate::handle::Handle;
use crate::slot_map::SlotMap;
use crate::texture_store::{TextureDescriptor, TextureStore};

/// Pixel format for runtime textures.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeTextureFormat {
    RGBA8 = 0,
    /// Stored as RGBA8 internally with alpha = 255.
    RGB8 = 1,
    RG8 = 2,
    R8 = 3,
    RGBA16F = 4,
    RG16F = 5,
    R32F = 6,
    /// Same byte layout as [`RGBA8`](Self::RGBA8) but backed by an sRGB GPU
    /// texture, so the GPU decodes sRGB -> linear on sample. Use for content
    /// authored in sRGB (e.g. decoded video/GIF frames) that feeds a material's
    /// base color, matching how loaded albedo images are uploaded.
    RGBA8Srgb = 7,
}

impl RuntimeTextureFormat {
    /// Bytes per pixel for this format.
    pub fn bytes_per_pixel(self) -> usize {
        match self {
            Self::RGBA8 | Self::RGB8 | Self::RGBA8Srgb => 4, // RGB8 stored as RGBA8
            Self::RG8 => 2,
            Self::R8 => 1,
            Self::RGBA16F => 8,
            Self::RG16F => 4,
            Self::R32F => 4,
        }
    }

    /// Number of channels written/read by the user for this format.
    pub fn user_channels(self) -> usize {
        match self {
            Self::RGBA8 | Self::RGBA8Srgb => 4,
            Self::RGB8 => 3,
            Self::RG8 => 2,
            Self::R8 => 1,
            Self::RGBA16F => 4,
            Self::RG16F => 2,
            Self::R32F => 1,
        }
    }

    /// Try to convert a u8 discriminant to a format variant.
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::RGBA8),
            1 => Some(Self::RGB8),
            2 => Some(Self::RG8),
            3 => Some(Self::R8),
            4 => Some(Self::RGBA16F),
            5 => Some(Self::RG16F),
            6 => Some(Self::R32F),
            7 => Some(Self::RGBA8Srgb),
            _ => None,
        }
    }
}

/// Texture filtering mode.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterMode {
    Point = 0,
    Bilinear = 1,
    Trilinear = 2,
}

impl FilterMode {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Point),
            1 => Some(Self::Bilinear),
            2 => Some(Self::Trilinear),
            _ => None,
        }
    }
}

/// Texture wrapping mode.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureWrapMode {
    Repeat = 0,
    Clamp = 1,
    Mirror = 2,
}

impl TextureWrapMode {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Repeat),
            1 => Some(Self::Clamp),
            2 => Some(Self::Mirror),
            _ => None,
        }
    }
}

/// A CPU-side runtime texture with an optional GPU backing texture.
pub struct RuntimeTexture {
    pub cpu_buffer: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub format: RuntimeTextureFormat,
    pub filter_mode: FilterMode,
    pub wrap_mode: TextureWrapMode,
    /// True when the CPU buffer has been modified but the GPU texture has not
    /// been updated yet.
    pub gpu_dirty: bool,
    /// GPU texture handle (created lazily on first `Apply`).
    pub gpu_texture: Option<crate::TextureHandle>,
}

/// Registry for runtime textures (Texture2D), backed by a generational slot map.
pub struct Tex2DRegistry {
    textures: SlotMap<RuntimeTexture>,
}

impl Resource for Tex2DRegistry {}

impl Tex2DRegistry {
    pub fn new() -> Self {
        Self {
            textures: SlotMap::new("runtime_texture"),
        }
    }

    /// Create a new runtime texture with the given dimensions and format.
    /// Returns `None` if width or height is zero.
    pub fn create(
        &mut self,
        width: u32,
        height: u32,
        format: RuntimeTextureFormat,
    ) -> Option<Handle<RuntimeTexture>> {
        if width == 0 || height == 0 {
            return None;
        }
        let buf_size = (width as usize) * (height as usize) * format.bytes_per_pixel();
        let tex = RuntimeTexture {
            cpu_buffer: vec![0u8; buf_size],
            width,
            height,
            format,
            filter_mode: FilterMode::Bilinear,
            wrap_mode: TextureWrapMode::Repeat,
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
    pub fn destroy_with_gpu_texture(
        &mut self,
        handle: Handle<RuntimeTexture>,
        textures: &mut TextureStore,
    ) -> bool {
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
        if x >= tex.width || y >= tex.height {
            return false;
        }
        let bpp = tex.format.bytes_per_pixel();
        let offset = ((y as usize) * (tex.width as usize) + (x as usize)) * bpp;
        write_pixel(
            &mut tex.cpu_buffer[offset..offset + bpp],
            tex.format,
            r,
            g,
            b,
            a,
        );
        tex.gpu_dirty = true;
        true
    }

    /// Get a single pixel from the CPU buffer. Returns `None` if the handle is
    /// invalid or coordinates are out of bounds.
    pub fn get_pixel(&self, handle: Handle<RuntimeTexture>, x: u32, y: u32) -> Option<[f32; 4]> {
        let tex = self.textures.get(handle).ok()?;
        if x >= tex.width || y >= tex.height {
            return None;
        }
        let bpp = tex.format.bytes_per_pixel();
        let offset = ((y as usize) * (tex.width as usize) + (x as usize)) * bpp;
        Some(read_pixel(
            &tex.cpu_buffer[offset..offset + bpp],
            tex.format,
        ))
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
    ) -> Option<crate::TextureHandle> {
        let tex = self.textures.get_mut(handle).ok()?;
        let gpu_texture = match tex.gpu_texture {
            Some(gpu_texture) => gpu_texture,
            None => {
                let handle = textures.create(
                    gpu,
                    &TextureDescriptor {
                        label: "runtime_texture",
                        size: wgpu::Extent3d {
                            width: tex.width,
                            height: tex.height,
                            depth_or_array_layers: 1,
                        },
                        format: runtime_texture_format(tex.format),
                        usage: wgpu::TextureUsages::TEXTURE_BINDING
                            | wgpu::TextureUsages::COPY_DST
                            | wgpu::TextureUsages::COPY_SRC,
                        mip_level_count: 1,
                        sample_count: 1,
                        dimension: wgpu::TextureDimension::D2,
                    },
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
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(tex.width * tex.format.bytes_per_pixel() as u32),
                        rows_per_image: Some(tex.height),
                    },
                    wgpu::Extent3d {
                        width: tex.width,
                        height: tex.height,
                        depth_or_array_layers: 1,
                    },
                )
                .ok()?;
            let encoder = gpu
                .device()
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("runtime_texture_upload_flush"),
                });
            gpu.submit(encoder.finish());
            tex.gpu_dirty = false;
        }

        Some(gpu_texture)
    }
}

impl Default for Tex2DRegistry {
    fn default() -> Self {
        Self::new()
    }
}

fn runtime_texture_format(format: RuntimeTextureFormat) -> wgpu::TextureFormat {
    match format {
        RuntimeTextureFormat::RGBA8 | RuntimeTextureFormat::RGB8 => wgpu::TextureFormat::Rgba8Unorm,
        RuntimeTextureFormat::RGBA8Srgb => wgpu::TextureFormat::Rgba8UnormSrgb,
        RuntimeTextureFormat::RG8 => wgpu::TextureFormat::Rg8Unorm,
        RuntimeTextureFormat::R8 => wgpu::TextureFormat::R8Unorm,
        RuntimeTextureFormat::RGBA16F => wgpu::TextureFormat::Rgba16Float,
        RuntimeTextureFormat::RG16F => wgpu::TextureFormat::Rg16Float,
        RuntimeTextureFormat::R32F => wgpu::TextureFormat::R32Float,
    }
}

/// Write a single pixel's RGBA f32 values into the buffer at the given offset.
fn write_pixel(buf: &mut [u8], format: RuntimeTextureFormat, r: f32, g: f32, b: f32, a: f32) {
    match format {
        RuntimeTextureFormat::RGBA8 | RuntimeTextureFormat::RGBA8Srgb => {
            buf[0] = (r.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            buf[1] = (g.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            buf[2] = (b.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            buf[3] = (a.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
        RuntimeTextureFormat::RGB8 => {
            // Stored as RGBA8 with alpha=255.
            buf[0] = (r.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            buf[1] = (g.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            buf[2] = (b.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            buf[3] = 255;
        }
        RuntimeTextureFormat::RG8 => {
            buf[0] = (r.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            buf[1] = (g.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
        RuntimeTextureFormat::R8 => {
            buf[0] = (r.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        }
        RuntimeTextureFormat::RGBA16F => {
            let bytes_r = f16_to_bytes(r);
            let bytes_g = f16_to_bytes(g);
            let bytes_b = f16_to_bytes(b);
            let bytes_a = f16_to_bytes(a);
            buf[0..2].copy_from_slice(&bytes_r);
            buf[2..4].copy_from_slice(&bytes_g);
            buf[4..6].copy_from_slice(&bytes_b);
            buf[6..8].copy_from_slice(&bytes_a);
        }
        RuntimeTextureFormat::RG16F => {
            let bytes_r = f16_to_bytes(r);
            let bytes_g = f16_to_bytes(g);
            buf[0..2].copy_from_slice(&bytes_r);
            buf[2..4].copy_from_slice(&bytes_g);
        }
        RuntimeTextureFormat::R32F => {
            buf[0..4].copy_from_slice(&r.to_le_bytes());
        }
    }
}

/// Read a single pixel from the buffer and return as RGBA f32 values.
fn read_pixel(buf: &[u8], format: RuntimeTextureFormat) -> [f32; 4] {
    match format {
        RuntimeTextureFormat::RGBA8 | RuntimeTextureFormat::RGBA8Srgb => [
            buf[0] as f32 / 255.0,
            buf[1] as f32 / 255.0,
            buf[2] as f32 / 255.0,
            buf[3] as f32 / 255.0,
        ],
        RuntimeTextureFormat::RGB8 => [
            buf[0] as f32 / 255.0,
            buf[1] as f32 / 255.0,
            buf[2] as f32 / 255.0,
            1.0,
        ],
        RuntimeTextureFormat::RG8 => [buf[0] as f32 / 255.0, buf[1] as f32 / 255.0, 0.0, 1.0],
        RuntimeTextureFormat::R8 => [buf[0] as f32 / 255.0, 0.0, 0.0, 1.0],
        RuntimeTextureFormat::RGBA16F => [
            f16_from_bytes(&buf[0..2]),
            f16_from_bytes(&buf[2..4]),
            f16_from_bytes(&buf[4..6]),
            f16_from_bytes(&buf[6..8]),
        ],
        RuntimeTextureFormat::RG16F => [
            f16_from_bytes(&buf[0..2]),
            f16_from_bytes(&buf[2..4]),
            0.0,
            1.0,
        ],
        RuntimeTextureFormat::R32F => [
            f32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]),
            0.0,
            0.0,
            1.0,
        ],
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
mod tests {
    use super::*;

    #[test]
    fn create_and_get() {
        let mut reg = Tex2DRegistry::new();
        let h = reg.create(4, 4, RuntimeTextureFormat::RGBA8).unwrap();
        let tex = reg.get(h).unwrap();
        assert_eq!(tex.width, 4);
        assert_eq!(tex.height, 4);
        assert_eq!(tex.cpu_buffer.len(), 4 * 4 * 4);
    }

    #[test]
    fn create_zero_size_fails() {
        let mut reg = Tex2DRegistry::new();
        assert!(reg.create(0, 4, RuntimeTextureFormat::RGBA8).is_none());
        assert!(reg.create(4, 0, RuntimeTextureFormat::RGBA8).is_none());
    }

    #[test]
    fn destroy_invalidates_handle() {
        let mut reg = Tex2DRegistry::new();
        let h = reg.create(2, 2, RuntimeTextureFormat::RGBA8).unwrap();
        assert!(reg.destroy(h));
        assert!(reg.get(h).is_none());
    }

    #[test]
    fn cpu_destroy_rejects_gpu_backed_texture() {
        let Some(gpu) = crate::test_helpers::try_init_gpu() else {
            return;
        };
        let mut reg = Tex2DRegistry::new();
        let mut textures = TextureStore::new();
        let h = reg.create(2, 2, RuntimeTextureFormat::RGBA8).unwrap();
        let gpu_texture = reg.ensure_gpu_texture(h, gpu, &mut textures).unwrap();
        gpu.device()
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();

        assert!(!reg.destroy(h));
        assert!(textures.view(gpu_texture).is_ok());
        assert!(reg.destroy_with_gpu_texture(h, &mut textures));
        gpu.device()
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        assert!(textures.view(gpu_texture).is_err());
    }

    #[test]
    fn stale_handle_after_reuse() {
        let mut reg = Tex2DRegistry::new();
        let h1 = reg.create(2, 2, RuntimeTextureFormat::RGBA8).unwrap();
        reg.destroy(h1);
        let h2 = reg.create(4, 4, RuntimeTextureFormat::RGBA8).unwrap();
        // h1 is stale, h2 reuses the slot
        assert!(reg.get(h1).is_none());
        let tex2 = reg.get(h2).unwrap();
        assert_eq!(tex2.width, 4);
    }

    #[test]
    fn set_get_pixel_rgba8() {
        let mut reg = Tex2DRegistry::new();
        let h = reg.create(4, 4, RuntimeTextureFormat::RGBA8).unwrap();
        assert!(reg.set_pixel(h, 1, 2, 1.0, 0.5, 0.0, 1.0));
        let px = reg.get_pixel(h, 1, 2).unwrap();
        assert!((px[0] - 1.0).abs() < 0.01);
        assert!((px[1] - 0.5).abs() < 0.01);
        assert!((px[2] - 0.0).abs() < 0.01);
        assert!((px[3] - 1.0).abs() < 0.01);
    }

    #[test]
    fn set_get_pixel_r8() {
        let mut reg = Tex2DRegistry::new();
        let h = reg.create(2, 2, RuntimeTextureFormat::R8).unwrap();
        assert!(reg.set_pixel(h, 0, 0, 0.75, 0.0, 0.0, 0.0));
        let px = reg.get_pixel(h, 0, 0).unwrap();
        assert!((px[0] - 0.75).abs() < 0.01);
        assert_eq!(px[1], 0.0);
    }

    #[test]
    fn set_get_pixel_r32f() {
        let mut reg = Tex2DRegistry::new();
        let h = reg.create(2, 2, RuntimeTextureFormat::R32F).unwrap();
        assert!(reg.set_pixel(h, 1, 1, 3.5, 0.0, 0.0, 0.0));
        let px = reg.get_pixel(h, 1, 1).unwrap();
        assert!((px[0] - 3.5).abs() < 1e-5);
    }

    #[test]
    fn pixel_out_of_bounds() {
        let mut reg = Tex2DRegistry::new();
        let h = reg.create(2, 2, RuntimeTextureFormat::RGBA8).unwrap();
        assert!(!reg.set_pixel(h, 2, 0, 1.0, 1.0, 1.0, 1.0));
        assert!(reg.get_pixel(h, 0, 2).is_none());
    }

    #[test]
    fn set_pixels_roundtrip() {
        let mut reg = Tex2DRegistry::new();
        let h = reg.create(2, 2, RuntimeTextureFormat::RGBA8).unwrap();
        let data: Vec<u8> = (0..16).collect();
        assert!(reg.set_pixels(h, &data));
        let got = reg.get_pixels(h).unwrap();
        assert_eq!(got, &data[..]);
    }

    #[test]
    fn set_pixels_wrong_length() {
        let mut reg = Tex2DRegistry::new();
        let h = reg.create(2, 2, RuntimeTextureFormat::RGBA8).unwrap();
        let data = vec![0u8; 8]; // too short
        assert!(!reg.set_pixels(h, &data));
    }

    #[test]
    fn set_pixel_marks_dirty() {
        let mut reg = Tex2DRegistry::new();
        let h = reg.create(2, 2, RuntimeTextureFormat::RGBA8).unwrap();
        assert!(!reg.get(h).unwrap().gpu_dirty);
        reg.set_pixel(h, 0, 0, 1.0, 0.0, 0.0, 1.0);
        assert!(reg.get(h).unwrap().gpu_dirty);
    }

    #[test]
    fn rgb8_stores_as_rgba8_with_full_alpha() {
        let mut reg = Tex2DRegistry::new();
        let h = reg.create(1, 1, RuntimeTextureFormat::RGB8).unwrap();
        reg.set_pixel(h, 0, 0, 0.5, 0.25, 0.75, 0.0); // alpha ignored
        let px = reg.get_pixel(h, 0, 0).unwrap();
        assert!((px[0] - 0.5).abs() < 0.01);
        assert!((px[1] - 0.25).abs() < 0.02);
        assert!((px[2] - 0.75).abs() < 0.01);
        assert_eq!(px[3], 1.0); // always 1.0 for RGB8
    }

    #[test]
    fn f16_roundtrip() {
        let values = [0.0f32, 1.0, 0.5, -1.0, 65504.0];
        for &v in &values {
            let bytes = f16_to_bytes(v);
            let back = f16_from_bytes(&bytes);
            assert!(
                (back - v).abs() < 0.001 * v.abs().max(0.001),
                "f16 roundtrip failed for {v}: got {back}"
            );
        }
    }

    #[test]
    fn handle_bits_roundtrip() {
        let mut reg = Tex2DRegistry::new();
        let h = reg.create(2, 2, RuntimeTextureFormat::RGBA8).unwrap();
        let bits = h.to_bits();
        let h2: Handle<RuntimeTexture> = unsafe { Handle::from_bits(bits) };
        assert!(reg.get(h2).is_some());
    }
}
