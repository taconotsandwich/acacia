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
}

impl RenderTextureFormat {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Default),
            1 => Some(Self::RGBA16Float),
            2 => Some(Self::R32Float),
            _ => None,
        }
    }

    pub fn color_format(self) -> TextureFormat {
        match self {
            Self::Default => TextureFormat::Rgba8UnormSrgb,
            Self::RGBA16Float => TextureFormat::Rgba16Float,
            Self::R32Float => TextureFormat::R32Float,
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
mod tests {
    use super::*;

    #[test]
    fn create_and_get() {
        let mut reg = RenderTextureRegistry::new();
        let h = reg.create(512, 512, RenderTextureFormat::Default).unwrap();
        let rt = reg.get(h).unwrap();
        assert_eq!(rt.width, 512);
        assert_eq!(rt.height, 512);
        assert_eq!(rt.format, RenderTextureFormat::Default);
        assert_eq!(rt.sample_count, 1);
    }

    #[test]
    fn create_zero_size_fails() {
        let mut reg = RenderTextureRegistry::new();
        assert!(reg.create(0, 512, RenderTextureFormat::Default).is_none());
        assert!(reg.create(512, 0, RenderTextureFormat::Default).is_none());
    }

    #[test]
    fn destroy_invalidates_handle() {
        let mut reg = RenderTextureRegistry::new();
        let h = reg.create(256, 256, RenderTextureFormat::Default).unwrap();
        assert!(reg.destroy(h));
        assert!(reg.get(h).is_none());
    }

    #[test]
    fn stale_handle_after_reuse() {
        let mut reg = RenderTextureRegistry::new();
        let h1 = reg.create(64, 64, RenderTextureFormat::Default).unwrap();
        reg.destroy(h1);
        let h2 = reg
            .create(128, 128, RenderTextureFormat::RGBA16Float)
            .unwrap();
        assert!(reg.get(h1).is_none());
        let rt2 = reg.get(h2).unwrap();
        assert_eq!(rt2.width, 128);
    }

    #[test]
    fn handle_bits_roundtrip() {
        let mut reg = RenderTextureRegistry::new();
        let h = reg.create(64, 64, RenderTextureFormat::Default).unwrap();
        let bits = h.to_bits();
        let h2: Handle<RenderTexture> = unsafe { Handle::from_bits(bits) };
        assert!(reg.get(h2).is_some());
    }

    #[test]
    fn create_with_gpu_allocates_and_destroy_releases_texture() {
        let Some(gpu) = crate::test_helpers::try_init_gpu() else {
            return;
        };
        let mut reg = RenderTextureRegistry::new();
        let mut textures = TextureStore::new();
        let h = reg
            .create_with_gpu(64, 32, RenderTextureFormat::Default, &gpu, &mut textures)
            .unwrap();
        let target = reg.ensure_gpu_target(h, &gpu, &mut textures).unwrap();
        assert_eq!(target.width, 64);
        assert_eq!(target.height, 32);
        assert_eq!(target.format, TextureFormat::Rgba8UnormSrgb);
        assert_eq!(target.sample_count, 1);
        assert_eq!(textures.sample_count(target.color_texture).unwrap(), 1);
        assert!(textures.view(target.color_texture).is_ok());
        assert!(reg.destroy_with_gpu_textures(h, &mut textures));
        assert!(textures.view(target.color_texture).is_err());
    }

    #[test]
    fn multisampled_render_texture_omits_the_copy_usages() {
        let Some(gpu) = crate::test_helpers::try_init_gpu() else {
            return;
        };
        let mut reg = RenderTextureRegistry::new();
        let mut textures = TextureStore::new();
        let handle = reg.create(64, 32, RenderTextureFormat::Default).unwrap();
        reg.get_mut(handle).unwrap().sample_count = 4;

        let target = reg.ensure_gpu_target(handle, &gpu, &mut textures).unwrap();
        let usage = textures.usage(target.color_texture).unwrap();
        assert_eq!(textures.sample_count(target.color_texture).unwrap(), 4);
        assert!(usage.contains(TextureUsages::RENDER_ATTACHMENT));
        assert!(!usage.intersects(TextureUsages::COPY_SRC | TextureUsages::COPY_DST));

        assert!(reg.destroy_with_gpu_textures(handle, &mut textures));
    }

    #[test]
    fn render_texture_formats_map_to_color_attachment_formats() {
        assert_eq!(
            RenderTextureFormat::Default.color_format(),
            TextureFormat::Rgba8UnormSrgb
        );
        assert_eq!(
            RenderTextureFormat::RGBA16Float.color_format(),
            TextureFormat::Rgba16Float
        );
    }
}
