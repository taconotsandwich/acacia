use acacia_rhi::{
    BufferUsages, ComputeCommand, ComputePassPacket, GraphicsFeatures, IndexFormat, RenderCommand,
    RenderPassPacket, RhiError, RhiResult,
};

use crate::{
    device::{
        NativeBindGroup, NativeComputePipeline, NativePipelineLayoutMetadata, NativeRenderPipeline,
        WgpuDevice,
    },
    pass_attachments::{validate_render_pass_attachments, RenderPassSignature},
};

impl WgpuDevice {
    pub(crate) fn preflight_compute(&self, packet: &ComputePassPacket) -> RhiResult<()> {
        if let Some(writes) = packet.timestamp_writes {
            self.check_timestamp_writes(writes)?;
        }
        let mut state = ComputeState {
            pipeline: None,
            bind_groups: empty_bind_groups(&self.info.capabilities),
        };
        for command in &packet.commands {
            match command {
                ComputeCommand::SetPipeline(handle) => {
                    state.pipeline = Some(self.compute_pipelines.lock().get_cloned(*handle)?);
                }
                ComputeCommand::SetBindGroup {
                    index,
                    bind_group,
                    dynamic_offsets,
                } => {
                    let group = self.bind_groups.lock().get_cloned(*bind_group)?;
                    for buffer in &group.buffers {
                        self.check_buffer_not_mapped(*buffer)?;
                    }
                    validate_dynamic_offsets(&group, dynamic_offsets)?;
                    set_bind_group(&mut state.bind_groups, *index, group)?;
                }
                ComputeCommand::SetImmediateData { offset, data } => {
                    let pipeline = state.pipeline.as_ref().ok_or_else(missing_pipeline)?;
                    validate_immediate_range(pipeline.layout.immediate_size, *offset, data.len())?;
                }
                ComputeCommand::DispatchWorkgroups(size) => {
                    if size.iter().any(|value| {
                        *value
                            > self
                                .info
                                .capabilities
                                .limits
                                .max_compute_workgroups_per_dimension
                    }) {
                        return Err(RhiError::LimitExceeded {
                            name: "max_compute_workgroups_per_dimension",
                            required: u64::from(*size.iter().max().unwrap_or(&0)),
                            supported: u64::from(
                                self.info
                                    .capabilities
                                    .limits
                                    .max_compute_workgroups_per_dimension,
                            ),
                        });
                    }
                    validate_compute_dispatch(&state)?;
                }
                ComputeCommand::DispatchWorkgroupsIndirect { buffer, offset } => {
                    validate_indirect_offset(*offset)?;
                    self.check_buffer_range(*buffer, *offset, 12, BufferUsages::INDIRECT)?;
                    validate_compute_dispatch(&state)?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn preflight_render(&self, packet: &RenderPassPacket) -> RhiResult<()> {
        let signature = validate_render_pass_attachments(self, &packet.descriptor)?;
        if let Some(writes) = packet.descriptor.timestamp_writes {
            self.check_timestamp_writes(writes)?;
        }
        let occlusion = packet
            .descriptor
            .occlusion_query_set
            .map(|handle| self.query_sets.lock().get_cloned(handle))
            .transpose()?;
        if occlusion
            .as_ref()
            .is_some_and(|query| query.descriptor.ty != acacia_rhi::QueryType::Occlusion)
        {
            return Err(invalid(
                "render pass occlusion query set has the wrong type",
            ));
        }
        let mut state = RenderState {
            pipeline: None,
            bind_groups: empty_bind_groups(&self.info.capabilities),
            vertex_buffers: vec![false; self.info.capabilities.limits.max_vertex_buffers as usize],
            index_format: None,
            occlusion_active: false,
        };
        for command in &packet.commands {
            match command {
                RenderCommand::SetPipeline(handle) => {
                    let pipeline = self.render_pipelines.lock().get_cloned(*handle)?;
                    validate_pipeline_pass(&pipeline, &signature)?;
                    state.pipeline = Some(pipeline);
                }
                RenderCommand::SetBindGroup {
                    index,
                    bind_group,
                    dynamic_offsets,
                } => {
                    let group = self.bind_groups.lock().get_cloned(*bind_group)?;
                    for buffer in &group.buffers {
                        self.check_buffer_not_mapped(*buffer)?;
                    }
                    validate_dynamic_offsets(&group, dynamic_offsets)?;
                    set_bind_group(&mut state.bind_groups, *index, group)?;
                }
                RenderCommand::SetVertexBuffer { slot, slice } => {
                    self.check_slice(*slice, BufferUsages::VERTEX)?;
                    if !slice.offset.is_multiple_of(wgpu::VERTEX_ALIGNMENT) {
                        return Err(invalid("vertex buffer offset is not four-byte aligned"));
                    }
                    let slot = usize::try_from(*slot)
                        .ok()
                        .filter(|slot| *slot < state.vertex_buffers.len())
                        .ok_or_else(|| invalid("vertex buffer slot exceeds the device limit"))?;
                    state.vertex_buffers[slot] = true;
                }
                RenderCommand::SetIndexBuffer { slice, format } => {
                    self.check_slice(*slice, BufferUsages::INDEX)?;
                    let alignment = index_size(*format);
                    let size = slice.size.unwrap_or_else(|| {
                        self.buffers
                            .lock()
                            .get_cloned(slice.buffer)
                            .map_or(0, |buffer| {
                                buffer.descriptor.size.saturating_sub(slice.offset)
                            })
                    });
                    if !slice.offset.is_multiple_of(alignment) || !size.is_multiple_of(alignment) {
                        return Err(invalid("index buffer range is not index-aligned"));
                    }
                    state.index_format = Some(*format);
                }
                RenderCommand::SetViewport {
                    x,
                    y,
                    width,
                    height,
                    min_depth,
                    max_depth,
                } => validate_viewport(
                    *x,
                    *y,
                    *width,
                    *height,
                    *min_depth,
                    *max_depth,
                    self.info.capabilities.limits.max_texture_dimension_2d,
                )?,
                RenderCommand::SetScissorRect {
                    x,
                    y,
                    width,
                    height,
                } => validate_scissor(*x, *y, *width, *height, signature.extent)?,
                RenderCommand::SetBlendConstant(color) => {
                    if ![color.r, color.g, color.b, color.a]
                        .into_iter()
                        .all(f64::is_finite)
                    {
                        return Err(invalid("blend constant components must be finite"));
                    }
                }
                RenderCommand::SetImmediateData { offset, data } => {
                    let pipeline = state.pipeline.as_ref().ok_or_else(missing_pipeline)?;
                    validate_immediate_range(pipeline.layout.immediate_size, *offset, data.len())?;
                }
                RenderCommand::BeginOcclusionQuery(index) => {
                    let query = occlusion.as_ref().ok_or_else(|| {
                        invalid("occlusion query command requires a pass query set")
                    })?;
                    if state.occlusion_active || *index >= query.descriptor.count {
                        return Err(invalid("occlusion query is nested or out of bounds"));
                    }
                    state.occlusion_active = true;
                }
                RenderCommand::EndOcclusionQuery => {
                    if !state.occlusion_active {
                        return Err(invalid("occlusion query end has no matching begin"));
                    }
                    state.occlusion_active = false;
                }
                RenderCommand::Draw { .. } => validate_render_draw(&state, false)?,
                RenderCommand::DrawIndexed { .. } => validate_render_draw(&state, true)?,
                RenderCommand::DrawIndirect { buffer, offset } => {
                    validate_render_draw(&state, false)?;
                    validate_indirect_offset(*offset)?;
                    self.check_buffer_range(*buffer, *offset, 16, BufferUsages::INDIRECT)?;
                }
                RenderCommand::DrawIndexedIndirect { buffer, offset } => {
                    validate_render_draw(&state, true)?;
                    validate_indirect_offset(*offset)?;
                    self.check_buffer_range(*buffer, *offset, 20, BufferUsages::INDIRECT)?;
                }
                RenderCommand::MultiDrawIndirect {
                    buffer,
                    offset,
                    count,
                } => {
                    require_feature(
                        self,
                        GraphicsFeatures::MULTI_DRAW_INDIRECT,
                        "MULTI_DRAW_INDIRECT",
                    )?;
                    validate_render_draw(&state, false)?;
                    validate_indirect_offset(*offset)?;
                    self.check_buffer_range(
                        *buffer,
                        *offset,
                        indirect_bytes(*count, 16)?,
                        BufferUsages::INDIRECT,
                    )?;
                }
                RenderCommand::MultiDrawIndexedIndirect {
                    buffer,
                    offset,
                    count,
                } => {
                    require_feature(
                        self,
                        GraphicsFeatures::MULTI_DRAW_INDIRECT,
                        "MULTI_DRAW_INDIRECT",
                    )?;
                    validate_render_draw(&state, true)?;
                    validate_indirect_offset(*offset)?;
                    self.check_buffer_range(
                        *buffer,
                        *offset,
                        indirect_bytes(*count, 20)?,
                        BufferUsages::INDIRECT,
                    )?;
                }
                RenderCommand::MultiDrawIndirectCount {
                    buffer,
                    offset,
                    count_buffer,
                    count_buffer_offset,
                    max_count,
                } => {
                    validate_counted_draw(
                        self,
                        &state,
                        false,
                        *buffer,
                        *offset,
                        *count_buffer,
                        *count_buffer_offset,
                        *max_count,
                        16,
                    )?;
                }
                RenderCommand::MultiDrawIndexedIndirectCount {
                    buffer,
                    offset,
                    count_buffer,
                    count_buffer_offset,
                    max_count,
                } => {
                    validate_counted_draw(
                        self,
                        &state,
                        true,
                        *buffer,
                        *offset,
                        *count_buffer,
                        *count_buffer_offset,
                        *max_count,
                        20,
                    )?;
                }
                RenderCommand::SetStencilReference(_) => {}
            }
        }
        if state.occlusion_active {
            return Err(invalid(
                "occlusion query is still active at the end of the pass",
            ));
        }
        Ok(())
    }
}

struct ComputeState {
    pipeline: Option<NativeComputePipeline>,
    bind_groups: Vec<Option<NativeBindGroup>>,
}

struct RenderState {
    pipeline: Option<NativeRenderPipeline>,
    bind_groups: Vec<Option<NativeBindGroup>>,
    vertex_buffers: Vec<bool>,
    index_format: Option<IndexFormat>,
    occlusion_active: bool,
}

fn validate_compute_dispatch(state: &ComputeState) -> RhiResult<()> {
    let pipeline = state.pipeline.as_ref().ok_or_else(missing_pipeline)?;
    validate_bound_groups(&pipeline.layout, &state.bind_groups)
}

fn validate_render_draw(state: &RenderState, indexed: bool) -> RhiResult<()> {
    let pipeline = state.pipeline.as_ref().ok_or_else(missing_pipeline)?;
    validate_bound_groups(&pipeline.layout, &state.bind_groups)?;
    for (slot, layout) in pipeline.descriptor.vertex.buffers.iter().enumerate() {
        if !layout.attributes.is_empty()
            && !state.vertex_buffers.get(slot).copied().unwrap_or(false)
        {
            return Err(invalid(format!("vertex buffer slot {slot} is not bound")));
        }
    }
    if indexed {
        let actual = state
            .index_format
            .ok_or_else(|| invalid("indexed draw has no index buffer"))?;
        if pipeline
            .descriptor
            .primitive
            .strip_index_format
            .is_some_and(|expected| expected != actual)
        {
            return Err(invalid(
                "index buffer format does not match the strip pipeline",
            ));
        }
    }
    Ok(())
}

fn validate_bound_groups(
    layout: &NativePipelineLayoutMetadata,
    groups: &[Option<NativeBindGroup>],
) -> RhiResult<()> {
    for (index, expected) in layout.bind_group_layouts.iter().enumerate() {
        let group = groups
            .get(index)
            .and_then(Option::as_ref)
            .ok_or_else(|| invalid(format!("bind group {index} is not set")))?;
        if group.layout != *expected {
            return Err(invalid(format!(
                "bind group {index} was created from a different layout"
            )));
        }
    }
    for requirement in layout.binding_requirements.iter() {
        let group = groups
            .get(requirement.group as usize)
            .and_then(Option::as_ref)
            .ok_or_else(|| invalid("required shader bind group is not set"))?;
        if let Some(minimum) = requirement.minimum_buffer_size {
            let sizes = group
                .buffer_sizes
                .iter()
                .find(|bound| bound.binding == requirement.binding)
                .ok_or_else(|| invalid("required shader buffer binding is absent"))?;
            if sizes.sizes.iter().any(|size| *size < minimum) {
                return Err(invalid(format!(
                    "buffer binding {}:{} is smaller than the shader requires",
                    requirement.group, requirement.binding
                )));
            }
        }
    }
    Ok(())
}

fn validate_pipeline_pass(
    pipeline: &NativeRenderPipeline,
    pass: &RenderPassSignature,
) -> RhiResult<()> {
    let colors: Vec<_> = pipeline
        .descriptor
        .fragment
        .as_ref()
        .map_or(&[][..], |fragment| fragment.targets.as_slice())
        .iter()
        .map(|target| target.map(|target| target.format))
        .collect();
    if colors != pass.colors
        || pipeline.descriptor.depth_stencil.map(|depth| depth.format) != pass.depth_stencil
        || pipeline.descriptor.multisample.count != pass.sample_count
        || pipeline.descriptor.multiview_mask != pass.multiview_mask
    {
        return Err(invalid(
            "render pipeline color, depth, sample, or multiview state is incompatible with the pass",
        ));
    }
    Ok(())
}

fn validate_dynamic_offsets(bind_group: &NativeBindGroup, offsets: &[u32]) -> RhiResult<()> {
    if bind_group.dynamic_bindings.len() != offsets.len() {
        return Err(invalid("bind group dynamic offset count is invalid"));
    }
    for (binding, offset) in bind_group.dynamic_bindings.iter().zip(offsets) {
        let offset = u64::from(*offset);
        if !offset.is_multiple_of(binding.alignment)
            || binding
                .base_offset
                .checked_add(offset)
                .and_then(|start| start.checked_add(binding.binding_size))
                .is_none_or(|end| end > binding.buffer_size)
        {
            return Err(invalid(format!(
                "dynamic offset for binding {} is unaligned or out of bounds",
                binding.binding
            )));
        }
    }
    Ok(())
}

fn validate_immediate_range(total: u32, offset: u32, length: usize) -> RhiResult<()> {
    let length = u32::try_from(length).map_err(|_| invalid("immediate data is too large"))?;
    if length == 0
        || !offset.is_multiple_of(wgpu::IMMEDIATE_DATA_ALIGNMENT)
        || !length.is_multiple_of(wgpu::IMMEDIATE_DATA_ALIGNMENT)
        || offset.checked_add(length).is_none_or(|end| end > total)
    {
        return Err(invalid(
            "immediate data range is empty, unaligned, overflowing, or outside the pipeline layout",
        ));
    }
    Ok(())
}

fn set_bind_group(
    groups: &mut [Option<NativeBindGroup>],
    index: u32,
    group: NativeBindGroup,
) -> RhiResult<()> {
    let slot = groups
        .get_mut(index as usize)
        .ok_or_else(|| invalid("bind group index exceeds the device limit"))?;
    *slot = Some(group);
    Ok(())
}

fn validate_viewport(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    min_depth: f32,
    max_depth: f32,
    max_dimension: u32,
) -> RhiResult<()> {
    let max_size = max_dimension as f32;
    let max_position = max_size * 2.0;
    if ![x, y, width, height, min_depth, max_depth]
        .into_iter()
        .all(f32::is_finite)
        || width < 0.0
        || height < 0.0
        || width > max_size
        || height > max_size
        || x < -max_position
        || y < -max_position
        || x + width > max_position - 1.0
        || y + height > max_position - 1.0
        || !(0.0..=1.0).contains(&min_depth)
        || !(min_depth..=1.0).contains(&max_depth)
    {
        return Err(invalid("viewport dimensions or depth range are invalid"));
    }
    Ok(())
}

fn validate_scissor(x: u32, y: u32, width: u32, height: u32, extent: [u32; 2]) -> RhiResult<()> {
    if x.checked_add(width).is_none_or(|end| end > extent[0])
        || y.checked_add(height).is_none_or(|end| end > extent[1])
    {
        return Err(invalid("scissor rectangle exceeds the render attachment"));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn validate_counted_draw(
    owner: &WgpuDevice,
    state: &RenderState,
    indexed: bool,
    buffer: acacia_rhi::BufferHandle,
    offset: u64,
    count_buffer: acacia_rhi::BufferHandle,
    count_offset: u64,
    max_count: u32,
    stride: u64,
) -> RhiResult<()> {
    require_feature(
        owner,
        GraphicsFeatures::MULTI_DRAW_INDIRECT_COUNT,
        "MULTI_DRAW_INDIRECT_COUNT",
    )?;
    validate_render_draw(state, indexed)?;
    validate_indirect_offset(offset)?;
    validate_indirect_offset(count_offset)?;
    owner.check_buffer_range(
        buffer,
        offset,
        indirect_bytes(max_count, stride)?,
        BufferUsages::INDIRECT,
    )?;
    owner.check_buffer_range(count_buffer, count_offset, 4, BufferUsages::INDIRECT)?;
    Ok(())
}

fn indirect_bytes(count: u32, stride: u64) -> RhiResult<u64> {
    if count == 0 {
        return Err(invalid("multi-draw count must be nonzero"));
    }
    u64::from(count)
        .checked_mul(stride)
        .ok_or_else(|| invalid("multi-draw indirect range overflows"))
}

fn validate_indirect_offset(offset: u64) -> RhiResult<()> {
    if offset.is_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT) {
        Ok(())
    } else {
        Err(invalid("indirect buffer offset is not four-byte aligned"))
    }
}

fn require_feature(
    owner: &WgpuDevice,
    feature: GraphicsFeatures,
    name: &'static str,
) -> RhiResult<()> {
    if owner.info.capabilities.features.contains(feature) {
        Ok(())
    } else {
        Err(RhiError::RequiredFeatureMissing { feature: name })
    }
}

fn empty_bind_groups(
    capabilities: &acacia_rhi::GraphicsCapabilities,
) -> Vec<Option<NativeBindGroup>> {
    vec![None; capabilities.limits.max_bind_groups as usize]
}

const fn index_size(format: IndexFormat) -> u64 {
    match format {
        IndexFormat::Uint16 => 2,
        IndexFormat::Uint32 => 4,
    }
}

fn missing_pipeline() -> RhiError {
    invalid("draw, dispatch, or immediate data command has no active pipeline")
}

fn invalid(reason: impl Into<String>) -> RhiError {
    RhiError::InvalidDescriptor {
        object: "compiled frame",
        reason: reason.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::{indirect_bytes, validate_immediate_range, validate_scissor, validate_viewport};

    #[test]
    fn immediate_ranges_require_pipeline_bounds_and_alignment() {
        assert!(validate_immediate_range(16, 4, 8).is_ok());
        assert!(validate_immediate_range(16, 2, 8).is_err());
        assert!(validate_immediate_range(16, 12, 8).is_err());
        assert!(validate_immediate_range(16, 0, 0).is_err());
    }

    #[test]
    fn dynamic_render_state_ranges_are_checked() {
        assert!(validate_viewport(0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 8).is_ok());
        assert!(validate_viewport(0.0, 0.0, f32::NAN, 1.0, 0.0, 1.0, 8).is_err());
        assert!(validate_scissor(4, 4, 4, 4, [8, 8]).is_ok());
        assert!(validate_scissor(5, 4, 4, 4, [8, 8]).is_err());
        assert_eq!(indirect_bytes(3, 16).expect("valid"), 48);
        assert!(indirect_bytes(0, 16).is_err());
    }
}
