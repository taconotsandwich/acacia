use std::ops::Range;

use super::CommandEncoder;
use crate::api::{
    BindGroup, Buffer, BufferSlice, Color, ComputePipeline, Extent3d, IndexFormat, RenderPipeline,
    TexelCopyBufferLayout, TexelCopyTextureInfo,
};

pub struct RenderPass<'a> {
    pub(super) encoder: &'a mut CommandEncoder,
    pub(super) packet: Option<acacia_rhi::RenderPassPacket>,
}

impl RenderPass<'_> {
    fn commands(&mut self) -> &mut Vec<acacia_rhi::RenderCommand> {
        &mut self.packet.as_mut().expect("render pass is live").commands
    }

    pub fn write_buffer_before(&mut self, buffer: &Buffer, offset: u64, data: &[u8]) {
        self.encoder.write_buffer(buffer, offset, data);
    }

    pub fn write_texture_before(
        &mut self,
        destination: TexelCopyTextureInfo<'_>,
        data: &[u8],
        layout: TexelCopyBufferLayout,
        size: Extent3d,
    ) {
        self.encoder.write_texture(destination, data, layout, size);
    }

    pub fn set_pipeline(&mut self, pipeline: &RenderPipeline) {
        self.encoder.resources.retain_render_pipeline(pipeline);
        self.commands()
            .push(acacia_rhi::RenderCommand::SetPipeline(pipeline.raw()));
    }

    pub fn set_bind_group<'a>(
        &mut self,
        index: u32,
        bind_group: impl Into<Option<&'a BindGroup>>,
        dynamic_offsets: &[u32],
    ) {
        let bind_group = bind_group
            .into()
            .expect("Acacia does not use null bind-group unbinding");
        self.encoder.resources.retain_bind_group(bind_group);
        self.commands()
            .push(acacia_rhi::RenderCommand::SetBindGroup {
                index,
                bind_group: bind_group.raw(),
                dynamic_offsets: dynamic_offsets.to_vec(),
            });
    }

    pub fn set_vertex_buffer(&mut self, slot: u32, slice: BufferSlice<'_>) {
        self.encoder.resources.retain_buffer(slice.buffer);
        self.commands()
            .push(acacia_rhi::RenderCommand::SetVertexBuffer {
                slot,
                slice: slice.raw(),
            });
    }

    pub fn set_index_buffer(&mut self, slice: BufferSlice<'_>, format: IndexFormat) {
        self.encoder.resources.retain_buffer(slice.buffer);
        self.commands()
            .push(acacia_rhi::RenderCommand::SetIndexBuffer {
                slice: slice.raw(),
                format,
            });
    }

    pub fn set_viewport(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        min_depth: f32,
        max_depth: f32,
    ) {
        self.commands()
            .push(acacia_rhi::RenderCommand::SetViewport {
                x,
                y,
                width,
                height,
                min_depth,
                max_depth,
            });
    }

    pub fn set_scissor_rect(&mut self, x: u32, y: u32, width: u32, height: u32) {
        self.commands()
            .push(acacia_rhi::RenderCommand::SetScissorRect {
                x,
                y,
                width,
                height,
            });
    }

    pub fn set_blend_constant(&mut self, color: Color) {
        self.commands()
            .push(acacia_rhi::RenderCommand::SetBlendConstant(color));
    }

    pub fn set_stencil_reference(&mut self, reference: u32) {
        self.commands()
            .push(acacia_rhi::RenderCommand::SetStencilReference(reference));
    }

    pub fn draw(&mut self, vertices: Range<u32>, instances: Range<u32>) {
        self.commands().push(acacia_rhi::RenderCommand::Draw {
            vertices,
            instances,
        });
    }

    pub fn draw_indexed(&mut self, indices: Range<u32>, base_vertex: i32, instances: Range<u32>) {
        self.commands()
            .push(acacia_rhi::RenderCommand::DrawIndexed {
                indices,
                base_vertex,
                instances,
            });
    }

    pub fn draw_indirect(&mut self, buffer: &Buffer, offset: u64) {
        self.encoder.resources.retain_buffer(buffer);
        self.commands()
            .push(acacia_rhi::RenderCommand::DrawIndirect {
                buffer: buffer.raw(),
                offset,
            });
    }

    pub fn draw_indexed_indirect(&mut self, buffer: &Buffer, offset: u64) {
        self.encoder.resources.retain_buffer(buffer);
        self.commands()
            .push(acacia_rhi::RenderCommand::DrawIndexedIndirect {
                buffer: buffer.raw(),
                offset,
            });
    }

    pub fn multi_draw_indirect(&mut self, buffer: &Buffer, offset: u64, count: u32) {
        self.encoder.resources.retain_buffer(buffer);
        self.commands()
            .push(acacia_rhi::RenderCommand::MultiDrawIndirect {
                buffer: buffer.raw(),
                offset,
                count,
            });
    }

    pub fn multi_draw_indexed_indirect(&mut self, buffer: &Buffer, offset: u64, count: u32) {
        self.encoder.resources.retain_buffer(buffer);
        self.commands()
            .push(acacia_rhi::RenderCommand::MultiDrawIndexedIndirect {
                buffer: buffer.raw(),
                offset,
                count,
            });
    }
}

impl Drop for RenderPass<'_> {
    fn drop(&mut self) {
        if let Some(packet) = self.packet.take() {
            self.encoder
                .packet
                .operations
                .push(acacia_rhi::FrameOperation::Render(packet));
        }
    }
}

pub struct ComputePass<'a> {
    pub(super) encoder: &'a mut CommandEncoder,
    pub(super) packet: Option<acacia_rhi::ComputePassPacket>,
}

impl ComputePass<'_> {
    fn commands(&mut self) -> &mut Vec<acacia_rhi::ComputeCommand> {
        &mut self.packet.as_mut().expect("compute pass is live").commands
    }

    pub fn write_buffer_before(&mut self, buffer: &Buffer, offset: u64, data: &[u8]) {
        self.encoder.write_buffer(buffer, offset, data);
    }

    pub fn write_texture_before(
        &mut self,
        destination: TexelCopyTextureInfo<'_>,
        data: &[u8],
        layout: TexelCopyBufferLayout,
        size: Extent3d,
    ) {
        self.encoder.write_texture(destination, data, layout, size);
    }

    pub fn set_pipeline(&mut self, pipeline: &ComputePipeline) {
        self.encoder.resources.retain_compute_pipeline(pipeline);
        self.commands()
            .push(acacia_rhi::ComputeCommand::SetPipeline(pipeline.raw()));
    }

    pub fn set_bind_group<'a>(
        &mut self,
        index: u32,
        bind_group: impl Into<Option<&'a BindGroup>>,
        dynamic_offsets: &[u32],
    ) {
        let bind_group = bind_group
            .into()
            .expect("Acacia does not use null bind-group unbinding");
        self.encoder.resources.retain_bind_group(bind_group);
        self.commands()
            .push(acacia_rhi::ComputeCommand::SetBindGroup {
                index,
                bind_group: bind_group.raw(),
                dynamic_offsets: dynamic_offsets.to_vec(),
            });
    }

    pub fn dispatch_workgroups(&mut self, x: u32, y: u32, z: u32) {
        self.commands()
            .push(acacia_rhi::ComputeCommand::DispatchWorkgroups([x, y, z]));
    }

    pub fn dispatch_workgroups_indirect(&mut self, buffer: &Buffer, offset: u64) {
        self.encoder.resources.retain_buffer(buffer);
        self.commands()
            .push(acacia_rhi::ComputeCommand::DispatchWorkgroupsIndirect {
                buffer: buffer.raw(),
                offset,
            });
    }
}

impl Drop for ComputePass<'_> {
    fn drop(&mut self) {
        if let Some(packet) = self.packet.take() {
            self.encoder
                .packet
                .operations
                .push(acacia_rhi::FrameOperation::Compute(packet));
        }
    }
}
