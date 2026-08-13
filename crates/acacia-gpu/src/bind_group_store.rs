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
mod tests {
    use super::*;
    use crate::api::{BindGroupLayoutEntry, BindingType, BufferBindingType, ShaderStages};
    use crate::buffer_store::{BufferDescriptor, BufferStore};
    use crate::test_helpers::try_init_gpu;
    use crate::BufferUsages;

    fn layout_descriptor() -> BindGroupLayoutDescriptor<'static> {
        const ENTRIES: [BindGroupLayoutEntry; 1] = [BindGroupLayoutEntry {
            binding: 0,
            visibility: ShaderStages::VERTEX,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }];
        BindGroupLayoutDescriptor {
            label: Some("test"),
            entries: &ENTRIES,
        }
    }

    #[test]
    fn create_bind_group_with_buffer() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut buffers = BufferStore::new();
        let textures = TextureStore::new();
        let samplers = SamplerCache::new();
        let mut store = BindGroupStore::new();
        let buffer = buffers.create(
            &gpu,
            &BufferDescriptor {
                label: "uniform",
                size: 64,
                usage: BufferUsages::UNIFORM,
            },
        );
        let layout = store.create_layout(&gpu, &layout_descriptor());
        assert!(store
            .create_group(
                &gpu,
                layout,
                &[BindGroupEntry::Buffer {
                    binding: 0,
                    handle: buffer,
                }],
                &buffers,
                &textures,
                &samplers,
            )
            .is_ok());
    }

    #[test]
    fn invalid_buffer_handle_returns_error() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut buffers = BufferStore::new();
        let textures = TextureStore::new();
        let samplers = SamplerCache::new();
        let mut store = BindGroupStore::new();
        let buffer = buffers.create(
            &gpu,
            &BufferDescriptor {
                label: "temp",
                size: 64,
                usage: BufferUsages::UNIFORM,
            },
        );
        buffers.destroy(buffer).unwrap();
        let layout = store.create_layout(&gpu, &layout_descriptor());
        assert!(store
            .create_group(
                &gpu,
                layout,
                &[BindGroupEntry::Buffer {
                    binding: 0,
                    handle: buffer,
                }],
                &buffers,
                &textures,
                &samplers,
            )
            .is_err());
    }
}
