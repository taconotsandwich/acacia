use std::collections::HashMap;

use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureStore,
    api::{Buffer, ComputePass, RenderPass, TexelCopyTextureInfo},
};
use acacia_rhi::{BufferDataLayout, Extent3d};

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

pub struct RenderPassContext<'a> {
    pass: RenderPass<'a>,
}

impl<'a> RenderPassContext<'a> {
    pub(crate) fn new(pass: RenderPass<'a>) -> Self {
        Self { pass }
    }

    pub fn pass(&mut self) -> &mut RenderPass<'a> {
        &mut self.pass
    }

    pub fn write_buffer(&mut self, buffer: &Buffer, offset: u64, data: &[u8]) {
        self.pass.write_buffer_before(buffer, offset, data);
    }

    pub fn write_texture(
        &mut self,
        destination: TexelCopyTextureInfo<'_>,
        data: &[u8],
        layout: BufferDataLayout,
        size: Extent3d,
    ) {
        self.pass.write_texture_before(destination, data, layout, size);
    }
}

pub struct ComputePassContext<'a> {
    pass: ComputePass<'a>,
}

impl<'a> ComputePassContext<'a> {
    pub(crate) fn new(pass: ComputePass<'a>) -> Self {
        Self { pass }
    }

    pub fn pass(&mut self) -> &mut ComputePass<'a> {
        &mut self.pass
    }

    pub fn write_buffer(&mut self, buffer: &Buffer, offset: u64, data: &[u8]) {
        self.pass.write_buffer_before(buffer, offset, data);
    }

    pub fn copy_buffer(
        &mut self,
        source: &Buffer,
        source_offset: u64,
        destination: &Buffer,
        destination_offset: u64,
        size: u64,
    ) {
        self.pass
            .copy_buffer_before(source, source_offset, destination, destination_offset, size);
    }

    pub fn write_texture(
        &mut self,
        destination: TexelCopyTextureInfo<'_>,
        data: &[u8],
        layout: BufferDataLayout,
        size: Extent3d,
    ) {
        self.pass.write_texture_before(destination, data, layout, size);
    }
}
