use acacia_rhi::{
    BufferSlice, BufferUsages, IndexFormat, LoadOp, RenderCommand, RenderPassPacket, RhiError,
    RhiResult, TextureFormat,
};
use objc2::runtime::ProtocolObject;
use objc2_foundation::NSString;
use objc2_metal::{
    MTLClearColor, MTLCommandBuffer, MTLCommandEncoder, MTLRenderCommandEncoder,
    MTLRenderPassDescriptor, MTLScissorRect, MTLViewport, MTLVisibilityResultMode,
};

use super::{
    bindings::{write_immediate_data, BoundGroup},
    device::MetalDevice,
    render_support::*,
    resources::{NativeBuffer, NativeQuerySet, NativeRenderPipeline},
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

pub(super) struct PassSignature {
    pub(super) colors: Vec<Option<(TextureFormat, u32)>>,
    pub(super) depth_stencil: Option<(TextureFormat, u32)>,
}

impl MetalDevice {
    pub(crate) fn encode_render(
        &self,
        command_buffer: &ProtocolObject<dyn MTLCommandBuffer>,
        packet: &RenderPassPacket,
        operation: usize,
    ) -> RhiResult<()> {
        if packet.descriptor.timestamp_writes.is_some() {
            return Err(RhiError::Unsupported {
                operation: "Metal timestamp writes are not advertised",
            });
        }
        let (descriptor, signature, query_set) = self.make_render_pass(packet)?;
        let encoder = command_buffer
            .renderCommandEncoderWithDescriptor(&descriptor)
            .ok_or_else(|| RhiError::DeviceLost {
                reason: "Metal could not create a render encoder".to_string(),
            })?;
        if let Some(label) = packet.descriptor.label.as_deref() {
            encoder.setLabel(Some(&NSString::from_str(label)));
        }
        let mut pipeline: Option<NativeRenderPipeline> = None;
        let mut groups = vec![None; self.info.capabilities.limits.max_bind_groups as usize];
        let mut vertex_buffers =
            vec![None; self.info.capabilities.limits.max_vertex_buffers as usize];
        let mut index_buffer: Option<IndexBinding> = None;
        let mut immediate_data = Vec::new();

        for (command_index, command) in packet.commands.iter().enumerate() {
            match command {
                RenderCommand::SetPipeline(handle) => {
                    let selected = self.render_pipelines.lock().get(*handle)?.clone();
                    validate_pipeline_signature(&selected, &signature)
                        .map_err(|reason| invalid(operation, command_index, reason))?;
                    apply_pipeline_state(&encoder, &selected);
                    immediate_data.resize(
                        immediate_data
                            .len()
                            .max(selected.immediate_data_size as usize),
                        0,
                    );
                    pipeline = Some(selected);
                }
                RenderCommand::SetBindGroup {
                    index,
                    bind_group,
                    dynamic_offsets,
                } => {
                    let group = self.bind_groups.lock().get(*bind_group)?.clone();
                    let bound = BoundGroup::new(
                        group,
                        dynamic_offsets,
                        self.info
                            .capabilities
                            .limits
                            .min_uniform_buffer_offset_alignment,
                        self.info
                            .capabilities
                            .limits
                            .min_storage_buffer_offset_alignment,
                    )?;
                    let destination = groups.get_mut(*index as usize).ok_or_else(|| {
                        invalid(
                            operation,
                            command_index,
                            "bind group index exceeds the device limit",
                        )
                    })?;
                    *destination = Some(bound);
                }
                RenderCommand::SetVertexBuffer { slot, slice } => {
                    let binding = self.resolve_vertex_binding(*slice)?;
                    let destination = vertex_buffers.get_mut(*slot as usize).ok_or_else(|| {
                        invalid(
                            operation,
                            command_index,
                            "vertex buffer slot exceeds the device limit",
                        )
                    })?;
                    *destination = Some(binding);
                }
                RenderCommand::SetIndexBuffer { slice, format } => {
                    index_buffer = Some(self.resolve_index_binding(*slice, *format)?);
                }
                RenderCommand::SetViewport {
                    x,
                    y,
                    width,
                    height,
                    min_depth,
                    max_depth,
                } => encoder.setViewport(MTLViewport {
                    originX: f64::from(*x),
                    originY: f64::from(*y),
                    width: f64::from(*width),
                    height: f64::from(*height),
                    znear: f64::from(*min_depth),
                    zfar: f64::from(*max_depth),
                }),
                RenderCommand::SetScissorRect {
                    x,
                    y,
                    width,
                    height,
                } => encoder.setScissorRect(MTLScissorRect {
                    x: *x as usize,
                    y: *y as usize,
                    width: *width as usize,
                    height: *height as usize,
                }),
                RenderCommand::SetBlendConstant(color) => encoder
                    .setBlendColorRed_green_blue_alpha(
                        color.r as f32,
                        color.g as f32,
                        color.b as f32,
                        color.a as f32,
                    ),
                RenderCommand::SetStencilReference(value) => {
                    encoder.setStencilReferenceValue(*value)
                }
                RenderCommand::SetImmediateData { offset, data } => write_immediate_data(
                    &mut immediate_data,
                    self.info.capabilities.limits.max_immediate_data_size,
                    *offset,
                    data,
                )?,
                RenderCommand::BeginOcclusionQuery(index) => {
                    let query = query_set.as_ref().ok_or_else(|| {
                        invalid(
                            operation,
                            command_index,
                            "render pass has no occlusion query set",
                        )
                    })?;
                    if *index >= query.descriptor.count {
                        return Err(invalid(
                            operation,
                            command_index,
                            "occlusion query index is out of bounds",
                        ));
                    }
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
                    if vertices.start > vertices.end || instances.start > instances.end {
                        return Err(invalid(operation, command_index, "draw range is reversed"));
                    }
                    let pipeline = require_pipeline(&pipeline, operation, command_index)?;
                    bind_draw_state(
                        &encoder,
                        pipeline,
                        &groups,
                        &vertex_buffers,
                        &immediate_data,
                    )?;
                    unsafe {
                        encoder.drawPrimitives_vertexStart_vertexCount_instanceCount_baseInstance(
                            primitive_type(pipeline.primitive.topology),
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
                    if indices.start > indices.end || instances.start > instances.end {
                        return Err(invalid(
                            operation,
                            command_index,
                            "indexed draw range is reversed",
                        ));
                    }
                    let pipeline = require_pipeline(&pipeline, operation, command_index)?;
                    let index = index_buffer.as_ref().ok_or_else(|| {
                        invalid(operation, command_index, "indexed draw has no index buffer")
                    })?;
                    validate_strip_index_format(pipeline, index)?;
                    let offset = index_byte_offset(index, indices.start, indices.len() as u32)?;
                    bind_draw_state(
                        &encoder,
                        pipeline,
                        &groups,
                        &vertex_buffers,
                        &immediate_data,
                    )?;
                    unsafe {
                        encoder.drawIndexedPrimitives_indexCount_indexType_indexBuffer_indexBufferOffset_instanceCount_baseVertex_baseInstance(primitive_type(pipeline.primitive.topology), indices.len(), index_type(index.format), &index.buffer.value, offset as usize, instances.len(), *base_vertex as isize, instances.start as usize);
                    }
                }
                RenderCommand::DrawIndirect { buffer, offset } => {
                    let pipeline = require_pipeline(&pipeline, operation, command_index)?;
                    let indirect = self.resolve_indirect(*buffer, *offset, 16)?;
                    bind_draw_state(
                        &encoder,
                        pipeline,
                        &groups,
                        &vertex_buffers,
                        &immediate_data,
                    )?;
                    unsafe {
                        encoder.drawPrimitives_indirectBuffer_indirectBufferOffset(
                            primitive_type(pipeline.primitive.topology),
                            &indirect.value,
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
                        operation,
                        command_index,
                    )?;
                }
                RenderCommand::MultiDrawIndirect {
                    buffer,
                    offset,
                    count,
                } => {
                    let pipeline = require_pipeline(&pipeline, operation, command_index)?;
                    let size = u64::from(*count) * 16;
                    let indirect = self.resolve_indirect(*buffer, *offset, size)?;
                    bind_draw_state(
                        &encoder,
                        pipeline,
                        &groups,
                        &vertex_buffers,
                        &immediate_data,
                    )?;
                    for draw in 0..*count {
                        unsafe {
                            encoder.drawPrimitives_indirectBuffer_indirectBufferOffset(
                                primitive_type(pipeline.primitive.topology),
                                &indirect.value,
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
                            operation,
                            command_index,
                        )?;
                    }
                }
                RenderCommand::MultiDrawIndirectCount { .. }
                | RenderCommand::MultiDrawIndexedIndirectCount { .. } => {
                    return Err(RhiError::Unsupported {
                        operation: "Metal indirect-count draws are not advertised",
                    })
                }
            }
        }
        encoder.endEncoding();
        Ok(())
    }

    fn make_render_pass(
        &self,
        packet: &RenderPassPacket,
    ) -> RhiResult<(
        objc2::rc::Retained<MTLRenderPassDescriptor>,
        PassSignature,
        Option<NativeQuerySet>,
    )> {
        if packet
            .descriptor
            .color_attachments
            .iter()
            .all(Option::is_none)
            && packet.descriptor.depth_stencil_attachment.is_none()
        {
            return Err(RhiError::InvalidDescriptor {
                object: "render pass",
                reason: "Metal render passes require at least one attachment".to_string(),
            });
        }
        let descriptor = MTLRenderPassDescriptor::new();
        let native_colors = descriptor.colorAttachments();
        let mut colors = Vec::with_capacity(packet.descriptor.color_attachments.len());
        let mut extent = None;
        for (index, attachment) in packet.descriptor.color_attachments.iter().enumerate() {
            let Some(attachment) = attachment else {
                colors.push(None);
                continue;
            };
            let view = self.texture_views.lock().get(attachment.view)?.clone();
            require_attachment(&view, false)?;
            validate_transient_ops(view.descriptor.memory, attachment.ops, "color attachment")?;
            extent = merge_extent(extent, &view)?;
            let resolve = attachment
                .resolve_target
                .map(|handle| self.texture_views.lock().get(handle).cloned())
                .transpose()?;
            let supports_resolve = self.info.capabilities.formats.iter().any(|format| {
                format.format == view.format
                    && format
                        .features
                        .contains(acacia_rhi::TextureFormatFeatures::MULTISAMPLE_RESOLVE)
            });
            validate_resolve(&view, resolve.as_ref(), supports_resolve)?;
            let native = unsafe { native_colors.objectAtIndexedSubscript(index) };
            native.setTexture(Some(&view.value));
            native.setResolveTexture(resolve.as_ref().map(|value| value.value.as_ref()));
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
            colors.push(Some((view.format, view.descriptor.sample_count)));
        }
        let depth_stencil = packet
            .descriptor
            .depth_stencil_attachment
            .map(|attachment| {
                let view = self.texture_views.lock().get(attachment.view)?.clone();
                require_attachment(&view, true)?;
                validate_depth_attachment(&view, attachment)?;
                extent = merge_extent(extent, &view)?;
                configure_depth_attachment(&descriptor, &view, attachment);
                Ok::<_, RhiError>((view.format, view.descriptor.sample_count))
            })
            .transpose()?;
        let query = packet
            .descriptor
            .occlusion_query_set
            .map(|handle| self.query_sets.lock().get(handle).cloned())
            .transpose()?;
        if let Some(query) = &query {
            descriptor.setVisibilityResultBuffer(Some(&query.buffer.value));
        }
        Ok((
            descriptor,
            PassSignature {
                colors,
                depth_stencil,
            },
            query,
        ))
    }

    fn resolve_vertex_binding(&self, slice: BufferSlice) -> RhiResult<VertexBinding> {
        let buffer = self.buffers.lock().get(slice.buffer)?.clone();
        if !buffer.descriptor.usage.contains(BufferUsages::VERTEX) {
            return Err(RhiError::UsageMismatch {
                reason: "vertex binding requires VERTEX usage".to_string(),
            });
        }
        let size = slice
            .size
            .unwrap_or(buffer.descriptor.size.saturating_sub(slice.offset));
        require_range(&buffer, slice.offset, size)?;
        Ok(VertexBinding {
            buffer,
            offset: slice.offset,
        })
    }

    fn resolve_index_binding(
        &self,
        slice: BufferSlice,
        format: IndexFormat,
    ) -> RhiResult<IndexBinding> {
        let buffer = self.buffers.lock().get(slice.buffer)?.clone();
        if !buffer.descriptor.usage.contains(BufferUsages::INDEX) {
            return Err(RhiError::UsageMismatch {
                reason: "index binding requires INDEX usage".to_string(),
            });
        }
        let size = slice
            .size
            .unwrap_or(buffer.descriptor.size.saturating_sub(slice.offset));
        require_range(&buffer, slice.offset, size)?;
        let alignment = index_size(format);
        if !slice.offset.is_multiple_of(alignment) || !size.is_multiple_of(alignment) {
            return Err(RhiError::InvalidDescriptor {
                object: "index buffer",
                reason: "range is not index-aligned".to_string(),
            });
        }
        Ok(IndexBinding {
            buffer,
            offset: slice.offset,
            size,
            format,
        })
    }

    fn resolve_indirect(
        &self,
        handle: acacia_rhi::BufferHandle,
        offset: u64,
        size: u64,
    ) -> RhiResult<NativeBuffer> {
        let buffer = self.buffers.lock().get(handle)?.clone();
        if !buffer.descriptor.usage.contains(BufferUsages::INDIRECT) || !offset.is_multiple_of(4) {
            return Err(RhiError::UsageMismatch {
                reason: "indirect buffer usage or alignment is invalid".to_string(),
            });
        }
        require_range(&buffer, offset, size)?;
        Ok(buffer)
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
        operation: usize,
        command_index: usize,
    ) -> RhiResult<()> {
        let pipeline = require_pipeline(pipeline, operation, command_index)?;
        let index = index_buffer
            .as_ref()
            .ok_or_else(|| invalid(operation, command_index, "indexed draw has no index buffer"))?;
        validate_strip_index_format(pipeline, index)?;
        let indirect = self.resolve_indirect(indirect_handle, offset, 20)?;
        bind_draw_state(encoder, pipeline, groups, vertex_buffers, immediate_data)?;
        unsafe {
            encoder.drawIndexedPrimitives_indexType_indexBuffer_indexBufferOffset_indirectBuffer_indirectBufferOffset(primitive_type(pipeline.primitive.topology), index_type(index.format), &index.buffer.value, index.offset as usize, &indirect.value, offset as usize);
        }
        Ok(())
    }
}
