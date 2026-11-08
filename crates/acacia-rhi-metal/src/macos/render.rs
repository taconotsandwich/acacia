use acacia_rhi::{
    BufferSlice, IndexFormat, LoadOp, RenderCommand, RenderPassPacket, RhiError, RhiResult,
};
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{
    MTLClearColor, MTLCommandBuffer, MTLCommandEncoder, MTLRenderCommandEncoder,
    MTLRenderPassDescriptor, MTLScissorRect, MTLViewport, MTLVisibilityResultMode,
};

use super::{
    bindings::{BoundGroup, write_immediate_data},
    device::MetalDevice,
    render_support::*,
    resources::{NativeBuffer, NativeQueryStorage, NativeRenderPipeline},
    timestamps::TimestampOrdering,
};

#[derive(Clone)]
pub(super) struct IndexBinding {
    pub(super) buffer: NativeBuffer,
    pub(super) offset: u64,
    pub(super) size: u64,
    pub(super) format: IndexFormat,
}

#[derive(Clone)]
pub(super) struct VertexBinding {
    pub(super) buffer: NativeBuffer,
    pub(super) offset: u64,
}

impl MetalDevice {
    pub(crate) fn encode_render(
        &self,
        command_buffer: &ProtocolObject<dyn MTLCommandBuffer>,
        packet: &RenderPassPacket,
        timestamp_ordering: &mut TimestampOrdering,
    ) -> RhiResult<()> {
        let sampled = self.has_stage_timestamp_writes(packet.descriptor.timestamp_writes);
        if sampled {
            timestamp_ordering.before_sampling(&self.native, command_buffer)?;
        }
        let descriptor = self.make_render_pass(packet);
        self.configure_render_timestamps(&descriptor, packet.descriptor.timestamp_writes)?;
        let encoder = command_buffer
            .renderCommandEncoderWithDescriptor(&descriptor)
            .ok_or_else(|| RhiError::DeviceLost {
                reason: "Metal could not create a render encoder".to_string(),
            })?;
        if let Some(label) = packet.descriptor.label.as_deref() {
            encoder.setLabel(Some(&NSString::from_str(label)));
        }
        self.sample_render_boundary(&encoder, packet.descriptor.timestamp_writes, true)?;
        let mut pipeline: Option<NativeRenderPipeline> = None;
        let mut groups = vec![None; self.info.capabilities.limits.max_bind_groups as usize];
        let mut vertex_buffers =
            vec![None; self.info.capabilities.limits.max_vertex_buffers as usize];
        let mut index_buffer: Option<IndexBinding> = None;
        let mut immediate_data = Vec::new();

        for command in &packet.commands {
            match command {
                RenderCommand::SetPipeline(handle) => {
                    let selected = self
                        .render_pipelines
                        .lock()
                        .get(*handle)
                        .expect("core validation requires live render pipeline handles")
                        .clone();
                    apply_pipeline_state(&encoder, &selected);
                    immediate_data.resize(
                        immediate_data
                            .len()
                            .max(selected.descriptor.immediate_data_size as usize),
                        0,
                    );
                    pipeline = Some(selected);
                }
                RenderCommand::SetBindGroup {
                    index,
                    bind_group,
                    dynamic_offsets,
                } => {
                    let group = self
                        .bind_groups
                        .lock()
                        .get(*bind_group)
                        .expect("core validation requires live bind group handles")
                        .clone();
                    let bound = BoundGroup::new(group, dynamic_offsets);
                    let destination = groups
                        .get_mut(*index as usize)
                        .expect("core validation bounds bind group indices");
                    *destination = Some(bound);
                }
                RenderCommand::SetVertexBuffer { slot, slice } => {
                    let binding = self.resolve_vertex_binding(*slice);
                    let destination = vertex_buffers
                        .get_mut(*slot as usize)
                        .expect("core validation bounds vertex buffer slots");
                    *destination = Some(binding);
                }
                RenderCommand::SetIndexBuffer { slice, format } => {
                    index_buffer = Some(self.resolve_index_binding(*slice, *format));
                }
                RenderCommand::SetViewport {
                    x,
                    y,
                    width,
                    height,
                    min_depth,
                    max_depth,
                } => {
                    encoder.setViewport(MTLViewport {
                        originX: f64::from(*x),
                        originY: f64::from(*y),
                        width: f64::from(*width),
                        height: f64::from(*height),
                        znear: f64::from(*min_depth),
                        zfar: f64::from(*max_depth),
                    });
                }
                RenderCommand::SetScissorRect {
                    x,
                    y,
                    width,
                    height,
                } => {
                    encoder.setScissorRect(MTLScissorRect {
                        x: *x as usize,
                        y: *y as usize,
                        width: *width as usize,
                        height: *height as usize,
                    });
                }
                RenderCommand::SetBlendConstant(color) => {
                    encoder.setBlendColorRed_green_blue_alpha(
                        color.r as f32,
                        color.g as f32,
                        color.b as f32,
                        color.a as f32,
                    );
                }
                RenderCommand::SetStencilReference(value) => {
                    encoder.setStencilReferenceValue(*value)
                }
                RenderCommand::SetImmediateData { offset, data } => {
                    write_immediate_data(&mut immediate_data, *offset, data);
                }
                RenderCommand::BeginOcclusionQuery(index) => {
                    encoder.setVisibilityResultMode_offset(
                        MTLVisibilityResultMode::Boolean,
                        *index as usize * 8,
                    );
                }
                RenderCommand::EndOcclusionQuery => {
                    encoder.setVisibilityResultMode_offset(MTLVisibilityResultMode::Disabled, 0)
                }
                RenderCommand::Draw {
                    vertices,
                    instances,
                } => {
                    let pipeline = pipeline
                        .as_ref()
                        .expect("core validation requires an active pipeline");
                    bind_draw_state(
                        &encoder,
                        pipeline,
                        &groups,
                        &vertex_buffers,
                        &immediate_data,
                    )?;
                    // SAFETY: core validation proved the vertex and instance ranges against the
                    // bound pipeline and vertex buffers.
                    unsafe {
                        encoder.drawPrimitives_vertexStart_vertexCount_instanceCount_baseInstance(
                            primitive_type(pipeline.descriptor.primitive.topology),
                            vertices.start as usize,
                            vertices.len(),
                            instances.len(),
                            instances.start as usize,
                        );
                    }
                }
                RenderCommand::DrawIndexed {
                    indices,
                    base_vertex,
                    instances,
                } => {
                    let pipeline = pipeline
                        .as_ref()
                        .expect("core validation requires an active pipeline");
                    let index = index_buffer
                        .as_ref()
                        .expect("core validation requires an index buffer for indexed draws");
                    let offset = index_byte_offset(index, indices.start, indices.len() as u32);
                    bind_draw_state(
                        &encoder,
                        pipeline,
                        &groups,
                        &vertex_buffers,
                        &immediate_data,
                    )?;
                    // SAFETY: core validation proved the index range against the bound index buffer
                    // and the instance range against the pipeline's vertex buffers.
                    unsafe {
                        encoder.drawIndexedPrimitives_indexCount_indexType_indexBuffer_indexBufferOffset_instanceCount_baseVertex_baseInstance(primitive_type(pipeline.descriptor.primitive.topology), indices.len(), index_type(index.format), index.buffer.value.argument(), offset as usize, instances.len(), *base_vertex as isize, instances.start as usize);
                    }
                }
                RenderCommand::DrawIndirect { buffer, offset } => {
                    let pipeline = pipeline
                        .as_ref()
                        .expect("core validation requires an active pipeline");
                    let indirect = self.resolve_indirect(*buffer);
                    bind_draw_state(
                        &encoder,
                        pipeline,
                        &groups,
                        &vertex_buffers,
                        &immediate_data,
                    )?;
                    // SAFETY: core validation proved the indirect buffer's usage and that its 16
                    // argument bytes lie inside it at this offset.
                    unsafe {
                        encoder.drawPrimitives_indirectBuffer_indirectBufferOffset(
                            primitive_type(pipeline.descriptor.primitive.topology),
                            indirect.value.argument(),
                            *offset as usize,
                        );
                    }
                }
                RenderCommand::DrawIndexedIndirect { buffer, offset } => {
                    self.encode_indexed_indirect(
                        &encoder,
                        &pipeline,
                        &groups,
                        &vertex_buffers,
                        &index_buffer,
                        &immediate_data,
                        *buffer,
                        *offset,
                    )?;
                }
                RenderCommand::MultiDrawIndirect {
                    buffer,
                    offset,
                    count,
                } => {
                    let pipeline = pipeline
                        .as_ref()
                        .expect("core validation requires an active pipeline");
                    let indirect = self.resolve_indirect(*buffer);
                    bind_draw_state(
                        &encoder,
                        pipeline,
                        &groups,
                        &vertex_buffers,
                        &immediate_data,
                    )?;
                    for draw in 0..*count {
                        // SAFETY: core validation proved the indirect buffer's usage and that
                        // `count` 16-byte argument records lie inside it from this offset.
                        unsafe {
                            encoder.drawPrimitives_indirectBuffer_indirectBufferOffset(
                                primitive_type(pipeline.descriptor.primitive.topology),
                                indirect.value.argument(),
                                (*offset + u64::from(draw) * 16) as usize,
                            );
                        }
                    }
                }
                RenderCommand::MultiDrawIndexedIndirect {
                    buffer,
                    offset,
                    count,
                } => {
                    for draw in 0..*count {
                        self.encode_indexed_indirect(
                            &encoder,
                            &pipeline,
                            &groups,
                            &vertex_buffers,
                            &index_buffer,
                            &immediate_data,
                            *buffer,
                            *offset + u64::from(draw) * 20,
                        )?;
                    }
                }
                RenderCommand::MultiDrawIndirectCount { .. }
                | RenderCommand::MultiDrawIndexedIndirectCount { .. } => {
                    unreachable!("core validation rejects Metal indirect-count draws")
                }
            }
        }
        self.sample_render_boundary(&encoder, packet.descriptor.timestamp_writes, false)?;
        encoder.endEncoding();
        if self.stage_timestamps() && !sampled {
            // An encoded render pass includes its attachment load/store operations.
            timestamp_ordering.mark_ordinary_work();
        }
        Ok(())
    }

    fn make_render_pass(
        &self,
        packet: &RenderPassPacket,
    ) -> objc2::rc::Retained<MTLRenderPassDescriptor> {
        let descriptor = MTLRenderPassDescriptor::new();
        let native_colors = descriptor.colorAttachments();
        for (index, attachment) in packet.descriptor.color_attachments.iter().enumerate() {
            let Some(attachment) = attachment else {
                continue;
            };
            let view = self
                .texture_views
                .lock()
                .get(attachment.view)
                .expect("core validation requires live render attachment views")
                .clone();
            let resolve = attachment.resolve_target.map(|handle| {
                self.texture_views
                    .lock()
                    .get(handle)
                    .expect("core validation requires live resolve attachment views")
                    .clone()
            });
            // SAFETY: render pass validation keeps the attachments within max_color_attachments, 8,
            // the length of Metal's color attachment array.
            let native = unsafe { native_colors.objectAtIndexedSubscript(index) };
            native.setTexture(Some(view.value.argument()));
            native.setResolveTexture(resolve.as_ref().map(|value| value.value.argument()));
            native.setLoadAction(load_action(attachment.ops.load));
            native.setStoreAction(color_store_action(attachment));
            if let LoadOp::Clear(color) = attachment.ops.load {
                native.setClearColor(MTLClearColor {
                    red: color.r,
                    green: color.g,
                    blue: color.b,
                    alpha: color.a,
                });
            }
        }
        if let Some(attachment) = packet.descriptor.depth_stencil_attachment {
            let view = self
                .texture_views
                .lock()
                .get(attachment.view)
                .expect("core validation requires live depth-stencil attachment views")
                .clone();
            configure_depth_attachment(&descriptor, &view, attachment);
        }
        let query = packet.descriptor.occlusion_query_set.map(|handle| {
            self.query_sets
                .lock()
                .get(handle)
                .expect("core validation requires live occlusion query sets")
                .clone()
        });
        if let Some(query) = &query
            && let NativeQueryStorage::Occlusion(buffer) = &query.storage
        {
            descriptor.setVisibilityResultBuffer(Some(buffer.value.argument()));
        }
        descriptor
    }

    fn resolve_vertex_binding(&self, slice: BufferSlice) -> VertexBinding {
        let buffer = self
            .buffers
            .lock()
            .get(slice.buffer)
            .expect("core validation requires live vertex buffer handles")
            .clone();
        VertexBinding {
            buffer,
            offset: slice.offset,
        }
    }

    fn resolve_index_binding(&self, slice: BufferSlice, format: IndexFormat) -> IndexBinding {
        let buffer = self
            .buffers
            .lock()
            .get(slice.buffer)
            .expect("core validation requires live index buffer handles")
            .clone();
        let size = slice
            .size
            .unwrap_or(buffer.descriptor.size.saturating_sub(slice.offset));
        IndexBinding {
            buffer,
            offset: slice.offset,
            size,
            format,
        }
    }

    fn resolve_indirect(&self, handle: acacia_rhi::BufferHandle) -> NativeBuffer {
        self.buffers
            .lock()
            .get(handle)
            .expect("core validation requires live indirect buffer handles")
            .clone()
    }

    #[allow(clippy::too_many_arguments)]
    fn encode_indexed_indirect(
        &self,
        encoder: &ProtocolObject<dyn MTLRenderCommandEncoder>,
        pipeline: &Option<NativeRenderPipeline>,
        groups: &[Option<BoundGroup>],
        vertex_buffers: &[Option<VertexBinding>],
        index_buffer: &Option<IndexBinding>,
        immediate_data: &[u8],
        indirect_handle: acacia_rhi::BufferHandle,
        offset: u64,
    ) -> RhiResult<()> {
        let pipeline = pipeline
            .as_ref()
            .expect("core validation requires an active pipeline");
        let index = index_buffer
            .as_ref()
            .expect("core validation requires an index buffer for indexed draws");
        let indirect = self.resolve_indirect(indirect_handle);
        bind_draw_state(encoder, pipeline, groups, vertex_buffers, immediate_data)?;
        // SAFETY: core validation proved the bound index buffer and that the indirect buffer's 20
        // argument bytes lie inside it at this offset.
        unsafe {
            encoder.drawIndexedPrimitives_indexType_indexBuffer_indexBufferOffset_indirectBuffer_indirectBufferOffset(primitive_type(pipeline.descriptor.primitive.topology), index_type(index.format), index.buffer.value.argument(), index.offset as usize, indirect.value.argument(), offset as usize);
        }
        Ok(())
    }
}
