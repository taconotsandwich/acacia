use acacia_ecs::Resource;

use crate::device::GpuDevice;
use crate::error::GpuError;
use crate::handle::{TextureHandle, TextureViewHandle};
use crate::slot_map::SlotMap;

#[allow(dead_code)]
pub struct TextureEntry {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub format: wgpu::TextureFormat,
    pub size: wgpu::Extent3d,
    pub mip_level_count: u32,
    pub sample_count: u32,
    pub usage: wgpu::TextureUsages,
}

pub struct TextureDescriptor<'a> {
    pub label: &'a str,
    pub size: wgpu::Extent3d,
    pub format: wgpu::TextureFormat,
    pub usage: wgpu::TextureUsages,
    pub mip_level_count: u32,
    pub sample_count: u32,
    pub dimension: wgpu::TextureDimension,
}

pub struct TextureStore {
    slots: SlotMap<TextureEntry>,
    views: SlotMap<wgpu::TextureView>,
}

impl Resource for TextureStore {}

impl TextureStore {
    pub fn new() -> Self {
        Self {
            slots: SlotMap::new("texture"),
            views: SlotMap::new("texture_view"),
        }
    }

    pub fn create(&mut self, gpu: &GpuDevice, desc: &TextureDescriptor) -> TextureHandle {
        let texture = gpu.device().create_texture(&wgpu::TextureDescriptor {
            label: Some(desc.label),
            size: desc.size,
            mip_level_count: desc.mip_level_count,
            sample_count: desc.sample_count,
            dimension: desc.dimension,
            format: desc.format,
            usage: desc.usage,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.slots.insert(TextureEntry {
            texture,
            view,
            format: desc.format,
            size: desc.size,
            mip_level_count: desc.mip_level_count,
            sample_count: desc.sample_count,
            usage: desc.usage,
        })
    }

    /// Imports a texture owned by an external presenter, such as a swapchain
    /// surface image, for the duration of one render graph execution.
    ///
    /// Remove the returned handle with `remove_imported` rather than `destroy`;
    /// destroying a swapchain image would invalidate the presenter-owned frame.
    pub fn import_external(
        &mut self,
        texture: &wgpu::Texture,
        format: wgpu::TextureFormat,
        size: wgpu::Extent3d,
        sample_count: u32,
    ) -> TextureHandle {
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let usage = texture.usage();
        self.slots.insert(TextureEntry {
            texture: texture.clone(),
            view,
            format,
            size,
            mip_level_count: 1,
            sample_count,
            usage,
        })
    }

    pub fn write(
        &self,
        gpu: &GpuDevice,
        handle: TextureHandle,
        data: &[u8],
        layout: wgpu::TexelCopyBufferLayout,
        size: wgpu::Extent3d,
    ) -> Result<(), GpuError> {
        self.write_mip(gpu, handle, 0, data, layout, size)
    }

    pub fn write_mip(
        &self,
        gpu: &GpuDevice,
        handle: TextureHandle,
        mip_level: u32,
        data: &[u8],
        layout: wgpu::TexelCopyBufferLayout,
        size: wgpu::Extent3d,
    ) -> Result<(), GpuError> {
        let entry = self.slots.get(handle)?;
        if mip_level >= entry.mip_level_count {
            return Err(GpuError::InvalidTextureMip {
                level: mip_level,
                mip_count: entry.mip_level_count,
            });
        }
        gpu.queue().write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &entry.texture,
                mip_level,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            data,
            layout,
            size,
        );
        Ok(())
    }

    pub fn view(&self, handle: TextureHandle) -> Result<&wgpu::TextureView, GpuError> {
        let entry = self.slots.get(handle)?;
        Ok(&entry.view)
    }

    pub fn texture(&self, handle: TextureHandle) -> Result<&wgpu::Texture, GpuError> {
        let entry = self.slots.get(handle)?;
        Ok(&entry.texture)
    }

    pub fn format(&self, handle: TextureHandle) -> Result<wgpu::TextureFormat, GpuError> {
        let entry = self.slots.get(handle)?;
        Ok(entry.format)
    }

    pub fn size(&self, handle: TextureHandle) -> Result<wgpu::Extent3d, GpuError> {
        let entry = self.slots.get(handle)?;
        Ok(entry.size)
    }

    pub fn sample_count(&self, handle: TextureHandle) -> Result<u32, GpuError> {
        let entry = self.slots.get(handle)?;
        Ok(entry.sample_count)
    }

    pub fn usage(&self, handle: TextureHandle) -> Result<wgpu::TextureUsages, GpuError> {
        let entry = self.slots.get(handle)?;
        Ok(entry.usage)
    }

    pub fn mip_level_count(&self, handle: TextureHandle) -> Result<u32, GpuError> {
        let entry = self.slots.get(handle)?;
        Ok(entry.mip_level_count)
    }

    pub fn destroy(&mut self, handle: TextureHandle) -> Result<(), GpuError> {
        let entry = self.slots.remove(handle)?;
        entry.texture.destroy();
        Ok(())
    }

    /// Release the store's ownership without explicitly destroying the texture.
    /// External clones remain usable until their final owner drops them.
    pub fn release(&mut self, handle: TextureHandle) -> Result<(), GpuError> {
        self.slots.remove(handle)?;
        Ok(())
    }

    pub fn remove_imported(&mut self, handle: TextureHandle) -> Result<(), GpuError> {
        self.release(handle)
    }

    /// Creates a custom `TextureView` for the given texture handle using the
    /// provided descriptor. The returned `TextureViewHandle` is stored
    /// independently from the texture's default view and must be destroyed
    /// separately with `destroy_texture_view`.
    pub fn create_texture_view(
        &mut self,
        texture_handle: TextureHandle,
        desc: &wgpu::TextureViewDescriptor,
    ) -> Result<TextureViewHandle, GpuError> {
        let entry = self.slots.get(texture_handle)?;
        let view = entry.texture.create_view(desc);
        Ok(self.views.insert(view))
    }

    /// Returns the `TextureView` associated with a `TextureViewHandle`.
    pub fn get_texture_view(
        &self,
        handle: TextureViewHandle,
    ) -> Result<&wgpu::TextureView, GpuError> {
        self.views.get(handle)
    }

    /// Destroys a `TextureView` created via `create_texture_view`.
    pub fn destroy_texture_view(&mut self, handle: TextureViewHandle) -> Result<(), GpuError> {
        self.views.remove(handle)?;
        Ok(())
    }
}

impl Default for TextureStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_helpers::try_init_gpu;

    #[test]
    fn create_texture_and_view() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut store = TextureStore::new();
        let handle = store.create(
            gpu,
            &TextureDescriptor {
                label: "test",
                size: wgpu::Extent3d {
                    width: 256,
                    height: 256,
                    depth_or_array_layers: 1,
                },
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
            },
        );
        assert!(store.view(handle).is_ok());
    }

    #[test]
    fn destroy_texture_stale_handle() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut store = TextureStore::new();
        let handle = store.create(
            gpu,
            &TextureDescriptor {
                label: "temp",
                size: wgpu::Extent3d {
                    width: 64,
                    height: 64,
                    depth_or_array_layers: 1,
                },
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
            },
        );
        store.destroy(handle).unwrap();
        assert!(store.view(handle).is_err());
    }

    #[test]
    fn release_keeps_external_texture_clones_alive() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut store = TextureStore::new();
        let handle = store.create(
            gpu,
            &TextureDescriptor {
                label: "shared",
                size: wgpu::Extent3d {
                    width: 32,
                    height: 16,
                    depth_or_array_layers: 1,
                },
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
            },
        );
        let external = store.texture(handle).unwrap().clone();

        store.release(handle).unwrap();

        assert!(store.texture(handle).is_err());
        assert_eq!(external.width(), 32);
        assert_eq!(external.height(), 16);
        let _view = external.create_view(&wgpu::TextureViewDescriptor::default());
    }

    #[test]
    fn write_mip_rejects_out_of_range_level() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut store = TextureStore::new();
        let handle = store.create(
            gpu,
            &TextureDescriptor {
                label: "mips",
                size: wgpu::Extent3d {
                    width: 4,
                    height: 4,
                    depth_or_array_layers: 1,
                },
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                mip_level_count: 2,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
            },
        );

        assert_eq!(store.mip_level_count(handle).unwrap(), 2);
        let err = store
            .write_mip(
                gpu,
                handle,
                2,
                &[255, 255, 255, 255],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4),
                    rows_per_image: Some(1),
                },
                wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            )
            .unwrap_err();
        assert!(matches!(
            err,
            GpuError::InvalidTextureMip {
                level: 2,
                mip_count: 2
            }
        ));
    }
}
