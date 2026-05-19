use acacia_ecs::Resource;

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
    layouts: SlotMap<wgpu::BindGroupLayout>,
    groups: SlotMap<wgpu::BindGroup>,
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
        desc: &wgpu::BindGroupLayoutDescriptor,
    ) -> BindGroupLayoutHandle {
        let layout = gpu.device().create_bind_group_layout(desc);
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
        let layout_ref = self.layouts.get(layout)?;

        let mut wgpu_entries = Vec::with_capacity(entries.len());
        // We need to collect the resolved resources so they live long enough for
        // the wgpu::BindGroupDescriptor reference. wgpu::BindingResource borrows
        // the underlying wgpu objects, so we need to hold refs.
        // For buffers: wgpu::BindingResource::Buffer needs a BufferBinding
        // which borrows the wgpu::Buffer.

        // Collect resolved refs first
        enum ResolvedResource<'a> {
            Buffer(&'a wgpu::Buffer),
            TextureView(&'a wgpu::TextureView),
            Sampler(&'a wgpu::Sampler),
        }

        let mut resolved = Vec::with_capacity(entries.len());
        for entry in entries {
            match entry {
                BindGroupEntry::Buffer { handle, .. } => {
                    resolved.push(ResolvedResource::Buffer(buffers.get(*handle)?));
                }
                BindGroupEntry::TextureView { handle, .. } => {
                    resolved.push(ResolvedResource::TextureView(textures.view(*handle)?));
                }
                BindGroupEntry::Sampler { handle, .. } => {
                    resolved.push(ResolvedResource::Sampler(samplers.get(*handle)?));
                }
            }
        }

        for (i, entry) in entries.iter().enumerate() {
            let binding = match entry {
                BindGroupEntry::Buffer { binding, .. } => *binding,
                BindGroupEntry::TextureView { binding, .. } => *binding,
                BindGroupEntry::Sampler { binding, .. } => *binding,
            };
            let resource = match &resolved[i] {
                ResolvedResource::Buffer(buf) => {
                    wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: buf,
                        offset: 0,
                        size: None,
                    })
                }
                ResolvedResource::TextureView(view) => wgpu::BindingResource::TextureView(view),
                ResolvedResource::Sampler(sampler) => wgpu::BindingResource::Sampler(sampler),
            };
            wgpu_entries.push(wgpu::BindGroupEntry { binding, resource });
        }

        let group = gpu.device().create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: layout_ref,
            entries: &wgpu_entries,
        });

        Ok(self.groups.insert(group))
    }

    pub fn get_layout(
        &self,
        handle: BindGroupLayoutHandle,
    ) -> Result<&wgpu::BindGroupLayout, GpuError> {
        self.layouts.get(handle)
    }

    pub fn get_group(&self, handle: BindGroupHandle) -> Result<&wgpu::BindGroup, GpuError> {
        self.groups.get(handle)
    }

    pub fn destroy_group(&mut self, handle: BindGroupHandle) -> Result<(), GpuError> {
        self.groups.remove(handle)?;
        Ok(())
    }

    pub fn destroy_layout(&mut self, handle: BindGroupLayoutHandle) -> Result<(), GpuError> {
        self.layouts.remove(handle)?;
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
    use crate::buffer_store::{BufferDescriptor, BufferStore};
    use crate::test_helpers::try_init_gpu;

    #[test]
    fn create_bind_group_with_buffer() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut buffers = BufferStore::new();
        let textures = TextureStore::new();
        let samplers = SamplerCache::new();
        let mut store = BindGroupStore::new();

        let buf_handle = buffers.create(
            gpu,
            &BufferDescriptor {
                label: "uniform",
                size: 64,
                usage: wgpu::BufferUsages::UNIFORM,
            },
        );

        let layout_handle = store.create_layout(
            gpu,
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("test"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            },
        );

        let result = store.create_group(
            gpu,
            layout_handle,
            &[BindGroupEntry::Buffer {
                binding: 0,
                handle: buf_handle,
            }],
            &buffers,
            &textures,
            &samplers,
        );
        assert!(result.is_ok());
    }

    #[test]
    fn invalid_buffer_handle_returns_error() {
        let Some(gpu) = try_init_gpu() else { return };
        let mut buffers = BufferStore::new();
        let textures = TextureStore::new();
        let samplers = SamplerCache::new();
        let mut store = BindGroupStore::new();

        let buf_handle = buffers.create(
            gpu,
            &BufferDescriptor {
                label: "temp",
                size: 64,
                usage: wgpu::BufferUsages::UNIFORM,
            },
        );
        buffers.destroy(buf_handle).unwrap();

        let layout_handle = store.create_layout(
            gpu,
            &wgpu::BindGroupLayoutDescriptor {
                label: Some("test"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            },
        );

        let result = store.create_group(
            gpu,
            layout_handle,
            &[BindGroupEntry::Buffer {
                binding: 0,
                handle: buf_handle,
            }],
            &buffers,
            &textures,
            &samplers,
        );
        assert!(result.is_err());
    }
}
