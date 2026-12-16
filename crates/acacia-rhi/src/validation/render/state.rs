use crate::{
    BindGroupHandle, CommandValidationError, GraphicsCapabilities, IndexFormat, RenderPipelineHandle, RhiResult,
};

use super::attachments::ResolvedRenderPassAttachments;
use crate::validation::{
    common::{invalid, validate_immediate_data},
    pass::PassBindings,
    resolver::{ResolvedRenderPipeline, ValidationResolver},
};

#[derive(Clone, Copy)]
struct IndexBinding {
    format: IndexFormat,
    size: u64,
}

pub(super) struct RenderState {
    pipeline: Option<ResolvedRenderPipeline>,
    bind_groups: PassBindings,
    vertex_buffers: Vec<bool>,
    index_binding: Option<IndexBinding>,
}

impl RenderState {
    pub(super) fn new(capabilities: &GraphicsCapabilities) -> Self {
        Self {
            pipeline: None,
            bind_groups: PassBindings::new(capabilities),
            vertex_buffers: vec![false; capabilities.limits.max_vertex_buffers as usize],
            index_binding: None,
        }
    }

    pub(super) fn set_pipeline(
        &mut self,
        operation: usize,
        command: Option<usize>,
        handle: RenderPipelineHandle,
        pass: &ResolvedRenderPassAttachments,
        resolver: &dyn ValidationResolver,
    ) -> RhiResult<()> {
        let pipeline = resolver.resolve_render_pipeline(handle)?;
        validate_pipeline_signature(operation, command, &pipeline, pass)?;
        self.pipeline = Some(pipeline);
        Ok(())
    }

    pub(super) fn set_bind_group(
        &mut self,
        operation: usize,
        command: Option<usize>,
        index: u32,
        bind_group: BindGroupHandle,
        dynamic_offsets: &[u32],
        resolver: &dyn ValidationResolver,
    ) -> RhiResult<()> {
        self.bind_groups
            .set(operation, command, index, bind_group, dynamic_offsets, resolver)
    }

    pub(super) fn set_vertex_buffer(&mut self, slot: u32) {
        self.vertex_buffers[slot as usize] = true;
    }

    pub(super) fn set_index_buffer(&mut self, format: IndexFormat, size: u64) {
        self.index_binding = Some(IndexBinding { format, size });
    }

    pub(super) fn index_binding(&self) -> (IndexFormat, u64) {
        let binding = self
            .index_binding
            .expect("indexed draw prerequisites require an index buffer");
        (binding.format, binding.size)
    }

    pub(super) fn validate_immediate_data(
        &self,
        operation: usize,
        command: Option<usize>,
        offset: u32,
        data: &[u8],
        capabilities: &GraphicsCapabilities,
    ) -> RhiResult<()> {
        validate_immediate_data(
            operation,
            command,
            offset,
            data,
            capabilities,
            self.pipeline
                .as_ref()
                .map(|pipeline| pipeline.descriptor.immediate_data_size),
        )
    }

    pub(super) fn validate_draw(&self, operation: usize, command: Option<usize>, indexed: bool) -> RhiResult<()> {
        self.validate_draw_prerequisites(operation, command, indexed)?;
        let pipeline = self
            .pipeline
            .as_ref()
            .expect("draw prerequisites require an active pipeline");
        let index_format = indexed.then(|| {
            self.index_binding
                .expect("indexed draw prerequisites require an index buffer")
                .format
        });
        self.bind_groups.validate(
            operation,
            command,
            &pipeline.descriptor.bind_group_layouts,
            &pipeline.binding_requirements,
        )?;
        for (slot, layout) in pipeline.descriptor.vertex.buffers.iter().enumerate() {
            if !layout.attributes.is_empty() && !self.vertex_buffers.get(slot).copied().unwrap_or(false) {
                return Err(invalid(
                    operation,
                    command,
                    CommandValidationError::UnboundVertexBufferSlot { slot: slot as u32 },
                ));
            }
        }
        if let Some(actual) = index_format
            && let Some(expected) = pipeline.descriptor.primitive.strip_index_format
            && expected != actual
        {
            return Err(invalid(
                operation,
                command,
                CommandValidationError::StripIndexFormatMismatch { expected, actual },
            ));
        }
        Ok(())
    }

    pub(super) fn validate_draw_prerequisites(
        &self,
        operation: usize,
        command: Option<usize>,
        indexed: bool,
    ) -> RhiResult<()> {
        if self.pipeline.is_none() {
            return Err(invalid(operation, command, CommandValidationError::NoActivePipeline));
        }
        if indexed && self.index_binding.is_none() {
            return Err(invalid(operation, command, CommandValidationError::MissingIndexBuffer));
        }
        Ok(())
    }
}

fn validate_pipeline_signature(
    operation: usize,
    command: Option<usize>,
    pipeline: &ResolvedRenderPipeline,
    pass: &ResolvedRenderPassAttachments,
) -> RhiResult<()> {
    let colors: Vec<_> = pipeline
        .descriptor
        .fragment
        .as_ref()
        .map_or(&[][..], |fragment| fragment.targets.as_slice())
        .iter()
        .map(|target| target.map(|target| target.format))
        .collect();
    if colors != pass.colors {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::RenderPipelineColorFormatsMismatch {
                pipeline: colors.into_boxed_slice(),
                pass: pass.colors.clone().into_boxed_slice(),
            },
        ));
    }
    let pipeline_depth = pipeline.descriptor.depth_stencil.map(|depth| depth.format);
    if pipeline_depth != pass.depth_stencil {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::RenderPipelineDepthStencilMismatch {
                pipeline: pipeline_depth,
                pass: pass.depth_stencil,
            },
        ));
    }
    if pipeline.descriptor.multisample.count != pass.sample_count {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::RenderPipelineSampleCountMismatch {
                pipeline: pipeline.descriptor.multisample.count,
                pass: pass.sample_count,
            },
        ));
    }
    if pipeline.descriptor.multiview_mask != pass.multiview_mask {
        return Err(invalid(
            operation,
            command,
            CommandValidationError::RenderPipelineMultiviewMaskMismatch {
                pipeline: pipeline.descriptor.multiview_mask,
                pass: pass.multiview_mask,
            },
        ));
    }
    Ok(())
}
