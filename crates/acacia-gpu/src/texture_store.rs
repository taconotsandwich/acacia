use acacia_ecs::Resource;
use acacia_rhi::{
    BufferDataLayout, Extent3d, Origin3d, TextureAspect, TextureDescriptor, TextureFormat, TextureUsages,
    TextureViewDescriptor,
};

use crate::api::{TexelCopyTextureInfo, Texture, TextureView};
use crate::device::GpuDevice;
use crate::error::GpuError;
use crate::handle::{GpuTextureId, GpuTextureViewId};
use crate::slot_map::SlotMap;

pub struct TextureEntry {
    pub texture: Texture,
    pub view: Option<TextureView>,
    pub format: TextureFormat,
    pub size: Extent3d,
    pub mip_level_count: u32,
    pub sample_count: u32,
    pub usage: TextureUsages,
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

    pub fn create(&mut self, gpu: &GpuDevice, desc: &TextureDescriptor) -> GpuTextureId {
        let texture = gpu.create_texture(desc).expect("validated Acacia texture descriptor");
        self.insert_texture(texture, desc.format, desc.size, desc.sample_count)
    }

    pub fn import_external(
        &mut self,
        texture: &Texture,
        format: TextureFormat,
        size: Extent3d,
        sample_count: u32,
    ) -> GpuTextureId {
        self.insert_texture(texture.clone(), format, size, sample_count)
    }

    fn insert_texture(
        &mut self,
        texture: Texture,
        format: TextureFormat,
        size: Extent3d,
        sample_count: u32,
    ) -> GpuTextureId {
        let usage = texture.usage();
        let view = usage
            .intersects(
                TextureUsages::TEXTURE_BINDING | TextureUsages::STORAGE_BINDING | TextureUsages::RENDER_ATTACHMENT,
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
        handle: GpuTextureId,
        data: &[u8],
        layout: BufferDataLayout,
        size: Extent3d,
    ) -> Result<(), GpuError> {
        self.write_mip(gpu, handle, 0, data, layout, size)
    }

    pub fn write_mip(
        &self,
        gpu: &GpuDevice,
        handle: GpuTextureId,
        mip_level: u32,
        data: &[u8],
        layout: BufferDataLayout,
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

    pub fn view(&self, handle: GpuTextureId) -> Result<&TextureView, GpuError> {
        self.slots.get(handle)?.view.as_ref().ok_or_else(|| {
            acacia_rhi::RhiError::UsageMismatch {
                reason: "texture views require sampling, storage, or render-attachment usage".to_string(),
            }
            .into()
        })
    }

    pub fn texture(&self, handle: GpuTextureId) -> Result<&Texture, GpuError> {
        Ok(&self.slots.get(handle)?.texture)
    }

    pub fn format(&self, handle: GpuTextureId) -> Result<TextureFormat, GpuError> {
        Ok(self.slots.get(handle)?.format)
    }

    pub fn size(&self, handle: GpuTextureId) -> Result<Extent3d, GpuError> {
        Ok(self.slots.get(handle)?.size)
    }

    pub fn sample_count(&self, handle: GpuTextureId) -> Result<u32, GpuError> {
        Ok(self.slots.get(handle)?.sample_count)
    }

    pub fn usage(&self, handle: GpuTextureId) -> Result<TextureUsages, GpuError> {
        Ok(self.slots.get(handle)?.usage)
    }

    pub fn mip_level_count(&self, handle: GpuTextureId) -> Result<u32, GpuError> {
        Ok(self.slots.get(handle)?.mip_level_count)
    }

    pub fn destroy(&mut self, handle: GpuTextureId) -> Result<(), GpuError> {
        self.slots.remove(handle)?.texture.destroy();
        Ok(())
    }

    pub fn release(&mut self, handle: GpuTextureId) -> Result<(), GpuError> {
        self.slots.remove(handle)?;
        Ok(())
    }

    pub fn remove_imported(&mut self, handle: GpuTextureId) -> Result<(), GpuError> {
        self.release(handle)
    }

    pub fn create_texture_view(
        &mut self,
        texture_handle: GpuTextureId,
        desc: &TextureViewDescriptor,
    ) -> Result<GpuTextureViewId, GpuError> {
        self.view(texture_handle)?;
        let view = self.slots.get(texture_handle)?.texture.create_view(desc);
        Ok(self.views.insert(view))
    }

    pub fn get_texture_view(&self, handle: GpuTextureViewId) -> Result<&TextureView, GpuError> {
        self.views.get(handle)
    }

    pub fn destroy_texture_view(&mut self, handle: GpuTextureViewId) -> Result<(), GpuError> {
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
