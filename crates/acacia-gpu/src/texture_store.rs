use acacia_ecs::Resource;

use crate::api::{
    TexelCopyTextureInfo, Texture, TextureDescriptor as DeviceTextureDescriptor, TextureView,
    TextureViewDescriptor,
};
use crate::device::GpuDevice;
use crate::error::GpuError;
use crate::handle::{TextureHandle, TextureViewHandle};
use crate::slot_map::SlotMap;
use crate::{
    Extent3d, MemoryIntent, Origin3d, TexelCopyBufferLayout, TextureAspect, TextureDimension,
    TextureFormat, TextureUsages,
};

pub struct TextureEntry {
    pub texture: Texture,
    pub view: Option<TextureView>,
    pub format: TextureFormat,
    pub size: Extent3d,
    pub mip_level_count: u32,
    pub sample_count: u32,
    pub usage: TextureUsages,
}

pub struct TextureDescriptor<'a> {
    pub label: &'a str,
    pub size: Extent3d,
    pub format: TextureFormat,
    pub usage: TextureUsages,
    pub mip_level_count: u32,
    pub sample_count: u32,
    pub dimension: TextureDimension,
}

pub struct TextureStore {
    slots: SlotMap<TextureEntry>,
    views: SlotMap<TextureView>,
}

impl Resource for TextureStore {}

impl TextureStore {
    pub fn new() -> Self {
        Self {
            slots: SlotMap::new("texture"),
            views: SlotMap::new("texture_view"),
        }
    }

    pub fn create(&mut self, gpu: &GpuDevice, desc: &TextureDescriptor<'_>) -> TextureHandle {
        self.create_with_memory(gpu, desc, MemoryIntent::GpuOnly)
    }

    pub fn create_with_memory(
        &mut self,
        gpu: &GpuDevice,
        desc: &TextureDescriptor<'_>,
        memory: MemoryIntent,
    ) -> TextureHandle {
        let texture = gpu
            .create_texture_with_memory(
                &DeviceTextureDescriptor {
                    label: Some(desc.label),
                    size: desc.size,
                    mip_level_count: desc.mip_level_count,
                    sample_count: desc.sample_count,
                    dimension: desc.dimension,
                    format: desc.format,
                    usage: desc.usage,
                    view_formats: &[],
                },
                memory,
            )
            .expect("validated Acacia texture descriptor");
        self.insert_texture(texture, desc.format, desc.size, desc.sample_count)
    }

    pub fn import_external(
        &mut self,
        texture: &Texture,
        format: TextureFormat,
        size: Extent3d,
        sample_count: u32,
    ) -> TextureHandle {
        self.insert_texture(texture.clone(), format, size, sample_count)
    }

    fn insert_texture(
        &mut self,
        texture: Texture,
        format: TextureFormat,
        size: Extent3d,
        sample_count: u32,
    ) -> TextureHandle {
        let usage = texture.usage();
        let view = usage
            .intersects(
                TextureUsages::TEXTURE_BINDING
                    | TextureUsages::STORAGE_BINDING
                    | TextureUsages::RENDER_ATTACHMENT,
            )
            .then(|| texture.create_view(&TextureViewDescriptor::default()));
        let mip_level_count = texture.mip_level_count();
        self.slots.insert(TextureEntry {
            texture,
            view,
            format,
            size,
            mip_level_count,
            sample_count,
            usage,
        })
    }

    pub fn write(
        &self,
        gpu: &GpuDevice,
        handle: TextureHandle,
        data: &[u8],
        layout: TexelCopyBufferLayout,
        size: Extent3d,
    ) -> Result<(), GpuError> {
        self.write_mip(gpu, handle, 0, data, layout, size)
    }

    pub fn write_mip(
        &self,
        gpu: &GpuDevice,
        handle: TextureHandle,
        mip_level: u32,
        data: &[u8],
        layout: TexelCopyBufferLayout,
        size: Extent3d,
    ) -> Result<(), GpuError> {
        let entry = self.slots.get(handle)?;
        if mip_level >= entry.mip_level_count {
            return Err(GpuError::InvalidTextureMip {
                level: mip_level,
                mip_count: entry.mip_level_count,
            });
        }
        gpu.write_texture(
            TexelCopyTextureInfo {
                texture: &entry.texture,
                mip_level,
                origin: Origin3d::default(),
                aspect: TextureAspect::All,
            },
            data,
            layout,
            size,
        )?;
        Ok(())
    }

    pub fn view(&self, handle: TextureHandle) -> Result<&TextureView, GpuError> {
        self.slots.get(handle)?.view.as_ref().ok_or_else(|| {
            acacia_rhi::RhiError::UsageMismatch {
                reason: "texture views require sampling, storage, or render-attachment usage"
                    .to_string(),
            }
            .into()
        })
    }

    pub fn texture(&self, handle: TextureHandle) -> Result<&Texture, GpuError> {
        Ok(&self.slots.get(handle)?.texture)
    }

    pub fn format(&self, handle: TextureHandle) -> Result<TextureFormat, GpuError> {
        Ok(self.slots.get(handle)?.format)
    }

    pub fn size(&self, handle: TextureHandle) -> Result<Extent3d, GpuError> {
        Ok(self.slots.get(handle)?.size)
    }

    pub fn sample_count(&self, handle: TextureHandle) -> Result<u32, GpuError> {
        Ok(self.slots.get(handle)?.sample_count)
    }

    pub fn usage(&self, handle: TextureHandle) -> Result<TextureUsages, GpuError> {
        Ok(self.slots.get(handle)?.usage)
    }

    pub fn mip_level_count(&self, handle: TextureHandle) -> Result<u32, GpuError> {
        Ok(self.slots.get(handle)?.mip_level_count)
    }

    pub fn destroy(&mut self, handle: TextureHandle) -> Result<(), GpuError> {
        self.slots.remove(handle)?.texture.destroy();
        Ok(())
    }

    pub fn release(&mut self, handle: TextureHandle) -> Result<(), GpuError> {
        self.slots.remove(handle)?;
        Ok(())
    }

    pub fn remove_imported(&mut self, handle: TextureHandle) -> Result<(), GpuError> {
        self.release(handle)
    }

    pub fn create_texture_view(
        &mut self,
        texture_handle: TextureHandle,
        desc: &TextureViewDescriptor<'_>,
    ) -> Result<TextureViewHandle, GpuError> {
        self.view(texture_handle)?;
        let view = self.slots.get(texture_handle)?.texture.create_view(desc);
        Ok(self.views.insert(view))
    }

    pub fn get_texture_view(&self, handle: TextureViewHandle) -> Result<&TextureView, GpuError> {
        self.views.get(handle)
    }

    pub fn destroy_texture_view(&mut self, handle: TextureViewHandle) -> Result<(), GpuError> {
        self.views.remove(handle)?.destroy();
        Ok(())
    }
}

impl Default for TextureStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/texture_store/mod.rs"]
mod tests;
