use core::ops::Range;

use acacia_core::color::{linear_to_srgb, srgb_to_linear};
use acacia_core::{FilterMode, TextureWrapMode, Vector4};
use acacia_ecs::Resource;

use acacia_rhi::{
    BufferDataLayout, Extent3d, GraphicsLimits, Handle, TextureDescriptor, TextureDimension, TextureUsages,
};

use crate::device::GpuDevice;
use crate::dropped_handles::{DroppedHandles, FinalizeOutcome, FinalizerRouter, RegisteredDroppedHandles};
use crate::engine::{RuntimeTextureState, texture_format_to_rhi};
use crate::handle::GpuTextureId;
use crate::slot_map::SlotMap;
use crate::texture_format::TextureFormat;
use crate::texture_store::TextureStore;

/// A CPU-side runtime texture entry with an optional GPU backing texture.
pub struct RuntimeTextureEntry {
    pub width: u32,
    pub height: u32,
    pub format: TextureFormat,
    pub filter_mode: FilterMode,
    pub wrap_mode: TextureWrapMode,
    pub(crate) state: RuntimeTextureState,
}

/// Why a runtime texture call was refused. The variants cross the C ABI by
/// their position, in the order of C# `RuntimeTextureError`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum RuntimeTextureError {
    #[error("a runtime texture needs a non-zero width and height, not {width}x{height}")]
    ZeroSize { width: u32, height: u32 },
    #[error("{format:?} is not a runtime texture format")]
    UnsupportedFormat { format: TextureFormat },
    #[error("a {width}x{height} {format:?} texture has more bytes than this machine can address")]
    SizeOverflow {
        width: u32,
        height: u32,
        format: TextureFormat,
    },
    #[error("a {width}x{height} texture is larger than this device's textures, at most {limit} texels on a side")]
    SideOverLimit { width: u32, height: u32, limit: u32 },
    #[error("the {bytes} bytes of a {width}x{height} texture could not be allocated")]
    Allocation { width: u32, height: u32, bytes: usize },
    #[error("the runtime texture handle no longer names a live texture")]
    InvalidHandle,
    #[error("pixel ({x}, {y}) is outside the runtime texture")]
    PixelOutOfBounds { x: u32, y: u32 },
    #[error("expected {expected} pixel bytes, found {found}")]
    DataLengthMismatch { expected: usize, found: usize },
    /// The world lacks the named resource that runtime textures need.
    #[error("the world has no {0}, which runtime textures need")]
    MissingResource(&'static str),
}

/// Handle to an entry in [`RuntimeTextureRegistry`].
pub type RuntimeTextureHandle = Handle<RuntimeTextureEntry>;

static FINALIZERS: FinalizerRouter<RuntimeTextureEntry> = FinalizerRouter::new();

/// Registry for runtime textures (Texture2D), backed by a generational slot map.
pub struct RuntimeTextureRegistry {
    textures: SlotMap<RuntimeTextureEntry>,
    dropped: RegisteredDroppedHandles<RuntimeTextureEntry>,
    limits: GraphicsLimits,
}

impl Resource for RuntimeTextureRegistry {}

impl RuntimeTextureRegistry {
    pub fn new() -> Self {
        Self::with_limits(GraphicsLimits::default())
    }

    /// Create a registry whose default creation checks use `limits`.
    pub fn with_limits(limits: GraphicsLimits) -> Self {
        let (dropped, first_gen, last_gen) = FINALIZERS.register();
        Self {
            textures: SlotMap::with_generation_range("runtime_texture", first_gen, last_gen),
            dropped,
            limits,
        }
    }

    /// The device limits used when creating textures without passing explicit limits.
    pub fn limits(&self) -> &GraphicsLimits {
        &self.limits
    }

    /// The list an owner that cannot reach the registry pushes its handle onto
    /// as it drops; `GpuPlugin` destroys those entries in `PostRender`.
    pub fn dropped_handles(&self) -> DroppedHandles<RuntimeTextureEntry> {
        self.dropped.handles()
    }

    /// Queue `handle` for destruction on the registry that created it, safe to
    /// call from threads with no bound world (such as the CLR finalizer thread).
    pub fn queue_finalized(handle: RuntimeTextureHandle) -> FinalizeOutcome {
        FINALIZERS.queue_drop(handle)
    }

    /// Create a runtime texture of `width` by `height` texels in `format`,
    /// its CPU pixels zeroed.
    ///
    /// Scripts choose the size, so it is checked before anything is
    /// allocated: the byte size for overflow, then each side against
    /// `limits`, the device's or [`GraphicsLimits::default`] without one.
    /// The pixels are reserved fallibly, and a refused size makes no
    /// texture.
    pub fn create(
        &mut self,
        width: u32,
        height: u32,
        format: TextureFormat,
        limits: &GraphicsLimits,
    ) -> Result<Handle<RuntimeTextureEntry>, RuntimeTextureError> {
        if width == 0 || height == 0 {
            return Err(RuntimeTextureError::ZeroSize { width, height });
        }
        if !format.supports_runtime_texture() {
            return Err(RuntimeTextureError::UnsupportedFormat { format });
        }
        let bytes = (width as usize)
            .checked_mul(height as usize)
            .and_then(|texels| texels.checked_mul(format.bytes_per_pixel()))
            .ok_or(RuntimeTextureError::SizeOverflow { width, height, format })?;
        let limit = limits.max_texture_dimension_2d;
        if width > limit || height > limit {
            return Err(RuntimeTextureError::SideOverLimit { width, height, limit });
        }
        let mut cpu_buffer = Vec::new();
        cpu_buffer
            .try_reserve_exact(bytes)
            .map_err(|_| RuntimeTextureError::Allocation { width, height, bytes })?;
        cpu_buffer.resize(bytes, 0);
        let tex = RuntimeTextureEntry {
            width,
            height,
            format,
            filter_mode: FilterMode::Linear,
            wrap_mode: TextureWrapMode::Repeat,
            state: RuntimeTextureState {
                cpu_buffer,
                gpu_dirty: false,
                gpu_texture: None,
                revision: 1,
            },
        };
        Ok(self.textures.insert(tex))
    }

    /// Destroy a runtime texture, returning `true` if it existed.
    ///
    /// Returns `false` for GPU-backed textures. Use
    /// [`Self::destroy_with_gpu_texture`] when a `TextureStore` is available.
    pub fn destroy(&mut self, handle: Handle<RuntimeTextureEntry>) -> bool {
        let Ok(texture) = self.textures.get(handle) else {
            return false;
        };
        if texture.state.gpu_texture.is_some() {
            return false;
        }
        self.textures.remove(handle).is_ok()
    }

    /// Destroy a runtime texture and its GPU backing texture, if any.
    pub fn destroy_with_gpu_texture(
        &mut self,
        handle: Handle<RuntimeTextureEntry>,
        textures: &mut TextureStore,
    ) -> bool {
        let Some(gpu_texture) = self.remove_entry(handle) else {
            return false;
        };
        if let Some(gpu_texture) = gpu_texture {
            let _ = textures.destroy(gpu_texture);
        }
        true
    }

    pub(crate) fn remove_entry(&mut self, handle: Handle<RuntimeTextureEntry>) -> Option<Option<GpuTextureId>> {
        let texture = self.textures.remove(handle).ok()?;
        Some(texture.state.gpu_texture)
    }

    /// Get an immutable reference to a runtime texture.
    pub fn get(&self, handle: Handle<RuntimeTextureEntry>) -> Option<&RuntimeTextureEntry> {
        self.textures.get(handle).ok()
    }

    /// Get a mutable reference to a runtime texture.
    pub fn get_mut(&mut self, handle: Handle<RuntimeTextureEntry>) -> Option<&mut RuntimeTextureEntry> {
        self.textures.get_mut(handle).ok()
    }

    /// Monotonic revision stamp bumped whenever CPU pixels are written.
    pub fn revision(&self, handle: Handle<RuntimeTextureEntry>) -> Option<u64> {
        self.textures.get(handle).ok().map(|entry| entry.state.revision)
    }

    /// Set one pixel in the CPU buffer to `value`, the channels a shader reads
    /// from it: an sRGB format stores the encoded color, an 8-bit format clamps
    /// each channel to 0 to 1, and a format with fewer channels drops the rest.
    pub fn set_pixel(
        &mut self,
        handle: Handle<RuntimeTextureEntry>,
        x: u32,
        y: u32,
        value: Vector4,
    ) -> Result<(), RuntimeTextureError> {
        let tex = self
            .textures
            .get_mut(handle)
            .map_err(|_| RuntimeTextureError::InvalidHandle)?;
        let texel = tex.texel(x, y)?;
        write_pixel(&mut tex.state.cpu_buffer[texel], tex.format, value)?;
        tex.state.gpu_dirty = true;
        tex.state.revision = tex.state.revision.wrapping_add(1);
        Ok(())
    }

    /// The channels a shader reads from one pixel of the CPU buffer. A channel
    /// the format lacks reads 0, or 1 for alpha.
    pub fn get_pixel(
        &self,
        handle: Handle<RuntimeTextureEntry>,
        x: u32,
        y: u32,
    ) -> Result<Vector4, RuntimeTextureError> {
        let tex = self
            .textures
            .get(handle)
            .map_err(|_| RuntimeTextureError::InvalidHandle)?;
        read_pixel(&tex.state.cpu_buffer[tex.texel(x, y)?], tex.format)
    }

    /// Replace the entire CPU buffer with raw pixel data. The data length must
    /// match `width * height * bytes_per_pixel`.
    pub fn set_pixels(&mut self, handle: Handle<RuntimeTextureEntry>, data: &[u8]) -> Result<(), RuntimeTextureError> {
        let tex = self
            .textures
            .get_mut(handle)
            .map_err(|_| RuntimeTextureError::InvalidHandle)?;
        let expected = tex.state.cpu_buffer.len();
        if data.len() != expected {
            return Err(RuntimeTextureError::DataLengthMismatch {
                expected,
                found: data.len(),
            });
        }
        tex.state.cpu_buffer.copy_from_slice(data);
        tex.state.gpu_dirty = true;
        tex.state.revision = tex.state.revision.wrapping_add(1);
        Ok(())
    }

    /// Get a reference to the raw CPU pixel buffer.
    pub fn get_pixels(&self, handle: Handle<RuntimeTextureEntry>) -> Option<&[u8]> {
        let tex = self.textures.get(handle).ok()?;
        Some(&tex.state.cpu_buffer)
    }

    /// Ensure the runtime texture has an up-to-date GPU texture allocation.
    /// `None` when `gpu` cannot hold a texture that large: one created
    /// without a device was checked against the default limits, which a
    /// device can undercut, and the store panics on a size it refuses.
    pub fn ensure_gpu_texture(
        &mut self,
        handle: Handle<RuntimeTextureEntry>,
        gpu: &GpuDevice,
        textures: &mut TextureStore,
    ) -> Option<GpuTextureId> {
        let tex = self.textures.get_mut(handle).ok()?;
        let gpu_texture = match tex.state.gpu_texture {
            Some(gpu_texture) => gpu_texture,
            None => {
                let limit = gpu.limits().max_texture_dimension_2d;
                if tex.width > limit || tex.height > limit {
                    return None;
                }
                let handle = textures.create(
                    gpu,
                    &TextureDescriptor::new(
                        Extent3d {
                            width: tex.width,
                            height: tex.height,
                            depth_or_array_layers: 1,
                        },
                        TextureDimension::D2,
                        texture_format_to_rhi(tex.format),
                        TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST | TextureUsages::COPY_SRC,
                    )
                    .with_label("runtime_texture"),
                );
                tex.state.gpu_texture = Some(handle);
                tex.state.gpu_dirty = true;
                handle
            }
        };

        if tex.state.gpu_dirty {
            textures
                .write(
                    gpu,
                    gpu_texture,
                    &tex.state.cpu_buffer,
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
            tex.state.gpu_dirty = false;
        }

        Some(gpu_texture)
    }
}

impl Default for RuntimeTextureRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl RuntimeTextureEntry {
    /// Where the pixel at (`x`, `y`) lies in the CPU buffer.
    fn texel(&self, x: u32, y: u32) -> Result<Range<usize>, RuntimeTextureError> {
        if x >= self.width || y >= self.height {
            return Err(RuntimeTextureError::PixelOutOfBounds { x, y });
        }
        let bytes = self.format.bytes_per_pixel();
        let start = (y as usize * self.width as usize + x as usize) * bytes;
        Ok(start..start + bytes)
    }
}

/// Store the channels of `value` in `format` in the bytes of one pixel.
fn write_pixel(buf: &mut [u8], format: TextureFormat, value: Vector4) -> Result<(), RuntimeTextureError> {
    let unorm = |channel: f32| (channel.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    let Vector4 { x, y, z, w } = value;
    match format {
        TextureFormat::Rgba8Unorm => buf.copy_from_slice(&[x, y, z, w].map(unorm)),
        TextureFormat::Rgba8UnormSrgb => {
            let encoded = |channel: f32| unorm(linear_to_srgb(channel.clamp(0.0, 1.0)));
            buf.copy_from_slice(&[encoded(x), encoded(y), encoded(z), unorm(w)]);
        }
        TextureFormat::Rg8Unorm => buf.copy_from_slice(&[x, y].map(unorm)),
        TextureFormat::R8Unorm => buf[0] = unorm(x),
        TextureFormat::Rgba16Float => buf.copy_from_slice([x, y, z, w].map(f16_to_bytes).as_flattened()),
        TextureFormat::Rg16Float => buf.copy_from_slice([x, y].map(f16_to_bytes).as_flattened()),
        TextureFormat::R32Float => buf.copy_from_slice(&x.to_le_bytes()),
        _ => return Err(RuntimeTextureError::UnsupportedFormat { format }),
    }
    Ok(())
}

/// The channels a shader reads from the bytes of one pixel in `format`.
fn read_pixel(buf: &[u8], format: TextureFormat) -> Result<Vector4, RuntimeTextureError> {
    let unorm = |byte: u8| f32::from(byte) / 255.0;
    Ok(match format {
        TextureFormat::Rgba8Unorm => Vector4::new(unorm(buf[0]), unorm(buf[1]), unorm(buf[2]), unorm(buf[3])),
        TextureFormat::Rgba8UnormSrgb => {
            let decoded = |byte: u8| srgb_to_linear(unorm(byte));
            Vector4::new(decoded(buf[0]), decoded(buf[1]), decoded(buf[2]), unorm(buf[3]))
        }
        TextureFormat::Rg8Unorm => Vector4::new(unorm(buf[0]), unorm(buf[1]), 0.0, 1.0),
        TextureFormat::R8Unorm => Vector4::new(unorm(buf[0]), 0.0, 0.0, 1.0),
        TextureFormat::Rgba16Float => Vector4::new(
            f16_from_bytes(&buf[0..2]),
            f16_from_bytes(&buf[2..4]),
            f16_from_bytes(&buf[4..6]),
            f16_from_bytes(&buf[6..8]),
        ),
        TextureFormat::Rg16Float => Vector4::new(f16_from_bytes(&buf[0..2]), f16_from_bytes(&buf[2..4]), 0.0, 1.0),
        TextureFormat::R32Float => Vector4::new(f32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]), 0.0, 0.0, 1.0),
        _ => return Err(RuntimeTextureError::UnsupportedFormat { format }),
    })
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
