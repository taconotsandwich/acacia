use acacia_ecs::Resource;

use crate::api::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use crate::device::GpuDevice;
use crate::handle::Handle;
use crate::slot_map::SlotMap;
use crate::texture_store::{TextureDescriptor, TextureStore};

/// A render target texture for offscreen rendering.
pub struct RenderTexture {
    pub width: u32,
    pub height: u32,
    pub format: RenderTextureFormat,
    pub sample_count: u32,
    pub color_texture: Option<crate::TextureHandle>,
    pub depth_texture: Option<crate::TextureHandle>,
}

/// GPU-backed color target for an offscreen render texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenderTextureTarget {
    pub color_texture: crate::TextureHandle,
    pub width: u32,
    pub height: u32,
    pub format: TextureFormat,
    pub sample_count: u32,
}

/// Format for render texture color attachments.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderTextureFormat {
    /// Bgra8Unorm -- matches the swapchain format.
    Default = 0,
    /// HDR rendering.
    RGBA16Float = 1,
    /// Depth-only / shadow maps.
    R32Float = 2,
    /// Full-precision HDR rendering.
    RGBA32Float = 3,
    /// Packed HDR rendering.
    RG11B10Ufloat = 4,
}

impl RenderTextureFormat {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Default),
            1 => Some(Self::RGBA16Float),
            2 => Some(Self::R32Float),
            3 => Some(Self::RGBA32Float),
            4 => Some(Self::RG11B10Ufloat),
            _ => None,
        }
    }

    pub fn color_format(self) -> TextureFormat {
        match self {
            Self::Default => TextureFormat::Rgba8UnormSrgb,
            Self::RGBA16Float => TextureFormat::Rgba16Float,
            Self::R32Float => TextureFormat::R32Float,
            Self::RGBA32Float => TextureFormat::Rgba32Float,
            Self::RG11B10Ufloat => TextureFormat::Rg11b10Ufloat,
        }
    }

    pub fn from_color_format(format: TextureFormat) -> Option<Self> {
        match format {
            TextureFormat::Rgba8UnormSrgb => Some(Self::Default),
            TextureFormat::Rgba16Float => Some(Self::RGBA16Float),
            TextureFormat::R32Float => Some(Self::R32Float),
            TextureFormat::Rgba32Float => Some(Self::RGBA32Float),
            TextureFormat::Rg11b10Ufloat => Some(Self::RG11B10Ufloat),
            _ => None,
        }
    }
}

/// Registry for render textures, backed by a generational slot map.
pub struct RenderTextureRegistry {
    targets: SlotMap<RenderTexture>,
}

impl Resource for RenderTextureRegistry {}

impl RenderTextureRegistry {
    pub fn new() -> Self {
        Self {
            targets: SlotMap::new("render_texture"),
        }
    }

    /// Create a new render texture. Returns `None` if width or height is zero.
    pub fn create(
        &mut self,
        width: u32,
        height: u32,
        format: RenderTextureFormat,
    ) -> Option<Handle<RenderTexture>> {
        if width == 0 || height == 0 {
            return None;
        }
        let rt = RenderTexture {
            width,
            height,
            format,
            sample_count: 1,
            color_texture: None,
            depth_texture: None,
        };
        Some(self.targets.insert(rt))
    }

    /// Create a render texture and allocate its GPU color target immediately.
    pub fn create_with_gpu(
        &mut self,
        width: u32,
        height: u32,
        format: RenderTextureFormat,
        gpu: &GpuDevice,
        textures: &mut TextureStore,
    ) -> Option<Handle<RenderTexture>> {
        let handle = self.create(width, height, format)?;
        if self.ensure_gpu_target(handle, gpu, textures).is_none() {
            let _ = self.targets.remove(handle);
            return None;
        }
        Some(handle)
    }

    /// Destroy a render texture, returning `true` if it existed.
    ///
    /// Returns `false` for GPU-backed render textures. Use
    /// [`Self::destroy_with_gpu_textures`] when a `TextureStore` is available.
    pub fn destroy(&mut self, handle: Handle<RenderTexture>) -> bool {
        let Ok(rt) = self.targets.get(handle) else {
            return false;
        };
        if rt.color_texture.is_some() || rt.depth_texture.is_some() {
            return false;
        }
        self.targets.remove(handle).is_ok()
    }

    /// Destroy a render texture and its GPU backing textures, if any.
    pub fn destroy_with_gpu_textures(
        &mut self,
        handle: Handle<RenderTexture>,
        textures: &mut TextureStore,
    ) -> bool {
        let Ok(rt) = self.targets.remove(handle) else {
            return false;
        };
        if let Some(color_texture) = rt.color_texture {
            let _ = textures.destroy(color_texture);
        }
        if let Some(depth_texture) = rt.depth_texture {
            let _ = textures.destroy(depth_texture);
        }
        true
    }

    /// Ensure this render texture has a GPU color attachment.
    pub fn ensure_gpu_target(
        &mut self,
        handle: Handle<RenderTexture>,
        gpu: &GpuDevice,
        textures: &mut TextureStore,
    ) -> Option<RenderTextureTarget> {
        let rt = self.targets.get_mut(handle).ok()?;
        let color_texture = match rt.color_texture {
            Some(color_texture) => color_texture,
            None => {
                // A multisampled texture cannot take part in a buffer-texture
                // copy, so it must not ask for the copy usages.
                let mut usage = TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING;
                if rt.sample_count == 1 {
                    usage |= TextureUsages::COPY_SRC | TextureUsages::COPY_DST;
                }
                let color_texture = textures.create(
                    gpu,
                    &TextureDescriptor {
                        label: "render_texture_color",
                        size: Extent3d {
                            width: rt.width,
                            height: rt.height,
                            depth_or_array_layers: 1,
                        },
                        format: rt.format.color_format(),
                        usage,
                        mip_level_count: 1,
                        sample_count: rt.sample_count,
                        dimension: TextureDimension::D2,
                    },
                );
                rt.color_texture = Some(color_texture);
                color_texture
            }
        };

        Some(RenderTextureTarget {
            color_texture,
            width: rt.width,
            height: rt.height,
            format: rt.format.color_format(),
            sample_count: rt.sample_count,
        })
    }

    /// Get an immutable reference to a render texture.
    pub fn get(&self, handle: Handle<RenderTexture>) -> Option<&RenderTexture> {
        self.targets.get(handle).ok()
    }

    /// Get a mutable reference to a render texture.
    #[allow(dead_code)]
    pub fn get_mut(&mut self, handle: Handle<RenderTexture>) -> Option<&mut RenderTexture> {
        self.targets.get_mut(handle).ok()
    }
}

impl Default for RenderTextureRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/render_texture/mod.rs"]
mod tests;
