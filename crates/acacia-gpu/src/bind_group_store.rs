use acacia_ecs::Resource;

use crate::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry as DeviceBindGroupEntry, BindGroupLayout,
    BindGroupLayoutDescriptor, BindingResource, BufferBinding,
};
use crate::buffer_store::BufferStore;
use crate::device::GpuDevice;
use crate::error::GpuError;
use crate::handle::{
    BindGroupHandle, BindGroupLayoutHandle, BufferHandle, SamplerHandle, TextureHandle,
};
use crate::sampler_cache::SamplerCache;
use crate::slot_map::SlotMap;
use crate::texture_store::TextureStore;

pub enum BindGroupEntry {
    Buffer { binding: u32, handle: BufferHandle },
    TextureView { binding: u32, handle: TextureHandle },
    Sampler { binding: u32, handle: SamplerHandle },
}

pub struct BindGroupStore {
    layouts: SlotMap<BindGroupLayout>,
    groups: SlotMap<BindGroup>,
}

impl Resource for BindGroupStore {}

impl BindGroupStore {
    pub fn new() -> Self {
        Self {
            layouts: SlotMap::new("bind_group_layout"),
            groups: SlotMap::new("bind_group"),
        }
    }

    pub fn create_layout(
        &mut self,
        gpu: &GpuDevice,
        desc: &BindGroupLayoutDescriptor<'_>,
    ) -> BindGroupLayoutHandle {
        let layout = gpu
            .create_bind_group_layout(desc)
            .expect("validated Acacia bind-group layout");
        self.layouts.insert(layout)
    }

    pub fn create_group(
        &mut self,
        gpu: &GpuDevice,
        layout: BindGroupLayoutHandle,
        entries: &[BindGroupEntry],
        buffers: &BufferStore,
        textures: &TextureStore,
        samplers: &SamplerCache,
    ) -> Result<BindGroupHandle, GpuError> {
        let layout = self.layouts.get(layout)?;
        let resolved = entries
            .iter()
            .map(|entry| {
                let (binding, resource) = match entry {
                    BindGroupEntry::Buffer { binding, handle } => (
                        *binding,
                        BindingResource::Buffer(BufferBinding {
                            buffer: buffers.get(*handle)?,
                            offset: 0,
                            size: None,
                        }),
                    ),
                    BindGroupEntry::TextureView { binding, handle } => (
                        *binding,
                        BindingResource::TextureView(textures.view(*handle)?),
                    ),
                    BindGroupEntry::Sampler { binding, handle } => {
                        (*binding, BindingResource::Sampler(samplers.get(*handle)?))
                    }
                };
                Ok(DeviceBindGroupEntry { binding, resource })
            })
            .collect::<Result<Vec<_>, GpuError>>()?;
        let group = gpu.create_bind_group(&BindGroupDescriptor {
            label: None,
            layout,
            entries: &resolved,
        })?;
        Ok(self.groups.insert(group))
    }

    pub fn get_layout(&self, handle: BindGroupLayoutHandle) -> Result<&BindGroupLayout, GpuError> {
        self.layouts.get(handle)
    }

    pub fn get_group(&self, handle: BindGroupHandle) -> Result<&BindGroup, GpuError> {
        self.groups.get(handle)
    }

    pub fn destroy_group(&mut self, handle: BindGroupHandle) -> Result<(), GpuError> {
        self.groups.remove(handle)?.destroy();
        Ok(())
    }

    pub fn destroy_layout(&mut self, handle: BindGroupLayoutHandle) -> Result<(), GpuError> {
        self.layouts.remove(handle)?.destroy();
        Ok(())
    }
}

impl Default for BindGroupStore {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/bind_group_store/mod.rs"]
mod tests;
