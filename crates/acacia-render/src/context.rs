use std::collections::HashMap;

use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureStore,
};

use crate::allocator::ResourceAllocations;
use crate::resource::VirtualResourceId;

/// GPU stores available to render pass execute callbacks for binding pipelines,
/// buffers, textures, bind groups, and samplers.
pub struct RenderResources<'a> {
    pub gpu: &'a GpuDevice,
    pub buffers: &'a BufferStore,
    pub textures: &'a TextureStore,
    pub pipelines: &'a PipelineCache,
    pub bind_groups: &'a BindGroupStore,
    pub samplers: &'a SamplerCache,
    pub allocations: &'a ResourceAllocations,
    pub resource_names: &'a HashMap<String, VirtualResourceId>,
}

/// Wrapper around `wgpu::RenderPass` passed to render pass execute callbacks.
pub struct RenderPassContext<'a> {
    pass: wgpu::RenderPass<'a>,
}

impl<'a> RenderPassContext<'a> {
    pub(crate) fn new(pass: wgpu::RenderPass<'a>) -> Self {
        Self { pass }
    }

    /// Access the underlying wgpu render pass for issuing draw commands.
    pub fn wgpu_pass(&mut self) -> &mut wgpu::RenderPass<'a> {
        &mut self.pass
    }
}

/// Wrapper around `wgpu::ComputePass` passed to compute pass execute callbacks.
pub struct ComputePassContext<'a> {
    pass: wgpu::ComputePass<'a>,
}

impl<'a> ComputePassContext<'a> {
    pub(crate) fn new(pass: wgpu::ComputePass<'a>) -> Self {
        Self { pass }
    }

    /// Access the underlying wgpu compute pass for issuing dispatch commands.
    pub fn wgpu_pass(&mut self) -> &mut wgpu::ComputePass<'a> {
        &mut self.pass
    }
}
