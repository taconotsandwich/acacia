use std::sync::Arc;

use acacia_rhi::{Color, IndexFormat, RenderCommand, RenderPassPacket, RhiError, RhiResult};
use ash::vk;

use super::{
    device::VulkanDevice, pass_state::PassState, pipelines::NativeRenderPipeline,
    render_attachments::PreparedRendering, submission_lifetime::RecordingResources,
};

const INDIRECT_DRAW_STRIDE: u32 = 16;
const INDIRECT_INDEXED_DRAW_STRIDE: u32 = 20;

struct CountedIndirect {
    indexed: bool,
    buffer: acacia_rhi::BufferHandle,
    offset: u64,
    count_buffer: acacia_rhi::BufferHandle,
    count_buffer_offset: u64,
    max_count: u32,
}

pub(super) struct RenderRecorder<'a> {
    device: &'a VulkanDevice,
    command_buffer: vk::CommandBuffer,
    resources: &'a mut RecordingResources,
}

impl<'a> RenderRecorder<'a> {
    pub fn new(
        device: &'a VulkanDevice,
        command_buffer: vk::CommandBuffer,
        resources: &'a mut RecordingResources,
    ) -> Self {
        Self {
            device,
            command_buffer,
            resources,
        }
    }

    pub fn record(&mut self, packet: &RenderPassPacket) -> RhiResult<()> {
        let attachments = PreparedRendering::new(self.device, self.resources, &packet.descriptor)?;
        let mut rendering_info = vk::RenderingInfo::default()
            .render_area(attachments.render_area)
            .layer_count(attachments.layer_count)
            .view_mask(attachments.view_mask)
            .color_attachments(&attachments.colors);
        if let Some(depth) = attachments.depth.as_ref() {
            rendering_info = rendering_info.depth_attachment(depth);
        }
        if let Some(stencil) = attachments.stencil.as_ref() {
            rendering_info = rendering_info.stencil_attachment(stencil);
        }
        self.begin_rendering(&rendering_info);
        self.set_default_dynamic_state(attachments.render_area);

        let mut pipeline = None;
        let mut state = PassState::default();
        let result = packet
            .commands
            .iter()
            .try_for_each(|command| self.record_command(command, &mut pipeline, &mut state));
        self.end_rendering();
        result
    }

    fn record_command(
        &mut self,
        command: &RenderCommand,
        pipeline: &mut Option<Arc<NativeRenderPipeline>>,
        state: &mut PassState,
    ) -> RhiResult<()> {
        match command {
            RenderCommand::SetPipeline(handle) => {
                let selected = self
                    .resources
                    .retain_render_pipeline(self.device, *handle)?;
                // SAFETY: the graphics pipeline belongs to this device, was created for dynamic
                // rendering, and remains retained through submission completion.
                unsafe {
                    self.device.owner.raw().cmd_bind_pipeline(
                        self.command_buffer,
                        vk::PipelineBindPoint::GRAPHICS,
                        selected.value,
                    );
                }
                state.prepare_immediate_data(selected.descriptor.immediate_data_size);
                *pipeline = Some(selected);
            }
            RenderCommand::SetBindGroup {
                index,
                bind_group,
                dynamic_offsets,
            } => state.set_bind_group(
                self.device,
                self.resources,
                *index,
                *bind_group,
                dynamic_offsets,
            )?,
            RenderCommand::SetVertexBuffer { slot, slice } => {
                let buffer = self.resources.retain_buffer(self.device, slice.buffer)?;
                // SAFETY: core validation checked the vertex slice usage, bounds, alignment, and
                // slot; the retained native buffer outlives command execution.
                unsafe {
                    self.device.owner.raw().cmd_bind_vertex_buffers(
                        self.command_buffer,
                        *slot,
                        &[buffer.value],
                        &[slice.offset],
                    );
                }
            }
            RenderCommand::SetIndexBuffer { slice, format } => {
                let buffer = self.resources.retain_buffer(self.device, slice.buffer)?;
                // SAFETY: core validation checked the index slice usage, bounds, and format
                // alignment; the retained native buffer outlives command execution.
                unsafe {
                    self.device.owner.raw().cmd_bind_index_buffer(
                        self.command_buffer,
                        buffer.value,
                        slice.offset,
                        index_type(*format),
                    );
                }
            }
            RenderCommand::SetViewport {
                x,
                y,
                width,
                height,
                min_depth,
                max_depth,
            } => {
                let viewport = viewport([*x, *y, *width, *height, *min_depth, *max_depth]);
                // SAFETY: core validation checked finite values and the Vulkan viewport bounds.
                unsafe {
                    self.device
                        .owner
                        .raw()
                        .cmd_set_viewport(self.command_buffer, 0, &[viewport]);
                }
            }
            RenderCommand::SetScissorRect {
                x,
                y,
                width,
                height,
            } => {
                let scissor = scissor_rect([*x, *y, *width, *height]);
                // SAFETY: core validation checked the scissor against the attachment extent, whose
                // Vulkan limits make the converted signed offsets representable.
                unsafe {
                    self.device
                        .owner
                        .raw()
                        .cmd_set_scissor(self.command_buffer, 0, &[scissor]);
                }
            }
            RenderCommand::SetBlendConstant(color) => {
                // SAFETY: core validation checked finite components and this dynamic state was
                // enabled on every graphics pipeline.
                unsafe {
                    self.device
                        .owner
                        .raw()
                        .cmd_set_blend_constants(self.command_buffer, &blend_constants(*color));
                }
            }
            RenderCommand::SetStencilReference(reference) => {
                // SAFETY: stencil reference is unrestricted and this dynamic state was enabled on
                // every graphics pipeline.
                unsafe {
                    self.device.owner.raw().cmd_set_stencil_reference(
                        self.command_buffer,
                        stencil_faces(),
                        *reference,
                    );
                }
            }
            RenderCommand::SetImmediateData { offset, data } => {
                state.set_immediate_data(*offset, data);
            }
            RenderCommand::BeginOcclusionQuery(_) => {
                return Err(RhiError::Unsupported {
                    operation: "Vulkan render BeginOcclusionQuery",
                });
            }
            RenderCommand::EndOcclusionQuery => {
                return Err(RhiError::Unsupported {
                    operation: "Vulkan render EndOcclusionQuery",
                });
            }
            RenderCommand::Draw {
                vertices,
                instances,
            } => {
                self.bind_draw_state(pipeline, state);
                // SAFETY: core validation checked ordered ranges and all draw prerequisites.
                unsafe {
                    self.device.owner.raw().cmd_draw(
                        self.command_buffer,
                        vertices.end - vertices.start,
                        instances.end - instances.start,
                        vertices.start,
                        instances.start,
                    );
                }
            }
            RenderCommand::DrawIndexed {
                indices,
                base_vertex,
                instances,
            } => {
                self.bind_draw_state(pipeline, state);
                // SAFETY: core validation checked the index range against the bound slice and all
                // indexed draw prerequisites.
                unsafe {
                    self.device.owner.raw().cmd_draw_indexed(
                        self.command_buffer,
                        indices.end - indices.start,
                        instances.end - instances.start,
                        indices.start,
                        *base_vertex,
                        instances.start,
                    );
                }
            }
            RenderCommand::DrawIndirect { buffer, offset } => {
                self.draw_indirect(*buffer, *offset, 1, INDIRECT_DRAW_STRIDE, pipeline, state)?;
            }
            RenderCommand::DrawIndexedIndirect { buffer, offset } => {
                self.draw_indexed_indirect(
                    *buffer,
                    *offset,
                    1,
                    INDIRECT_INDEXED_DRAW_STRIDE,
                    pipeline,
                    state,
                )?;
            }
            RenderCommand::MultiDrawIndirect {
                buffer,
                offset,
                count,
            } => self.draw_indirect(
                *buffer,
                *offset,
                *count,
                INDIRECT_DRAW_STRIDE,
                pipeline,
                state,
            )?,
            RenderCommand::MultiDrawIndexedIndirect {
                buffer,
                offset,
                count,
            } => self.draw_indexed_indirect(
                *buffer,
                *offset,
                *count,
                INDIRECT_INDEXED_DRAW_STRIDE,
                pipeline,
                state,
            )?,
            RenderCommand::MultiDrawIndirectCount {
                buffer,
                offset,
                count_buffer,
                count_buffer_offset,
                max_count,
            } => self.draw_indirect_count(
                CountedIndirect {
                    indexed: false,
                    buffer: *buffer,
                    offset: *offset,
                    count_buffer: *count_buffer,
                    count_buffer_offset: *count_buffer_offset,
                    max_count: *max_count,
                },
                pipeline,
                state,
            )?,
            RenderCommand::MultiDrawIndexedIndirectCount {
                buffer,
                offset,
                count_buffer,
                count_buffer_offset,
                max_count,
            } => self.draw_indirect_count(
                CountedIndirect {
                    indexed: true,
                    buffer: *buffer,
                    offset: *offset,
                    count_buffer: *count_buffer,
                    count_buffer_offset: *count_buffer_offset,
                    max_count: *max_count,
                },
                pipeline,
                state,
            )?,
        }
        Ok(())
    }

    fn bind_draw_state(&self, pipeline: &Option<Arc<NativeRenderPipeline>>, state: &PassState) {
        let pipeline = pipeline
            .as_ref()
            .expect("core validation requires a graphics pipeline before drawing");
        state.push_immediate_data(
            self.device,
            self.command_buffer,
            pipeline.layout.value,
            pipeline.layout.immediate_stages,
            pipeline.descriptor.immediate_data_size,
        );
        state.bind_groups(
            self.device,
            self.command_buffer,
            vk::PipelineBindPoint::GRAPHICS,
            pipeline.layout.value,
            pipeline.descriptor.bind_group_layouts.len(),
        );
    }

    fn draw_indirect(
        &mut self,
        handle: acacia_rhi::BufferHandle,
        offset: u64,
        count: u32,
        stride: u32,
        pipeline: &Option<Arc<NativeRenderPipeline>>,
        state: &PassState,
    ) -> RhiResult<()> {
        let buffer = self.resources.retain_buffer(self.device, handle)?;
        self.bind_draw_state(pipeline, state);
        // SAFETY: core validation checked the complete indirect range, usage, feature, and draw
        // state; the barrier schedule and retention cover the native buffer.
        unsafe {
            self.device.owner.raw().cmd_draw_indirect(
                self.command_buffer,
                buffer.value,
                offset,
                count,
                stride,
            );
        }
        Ok(())
    }

    fn draw_indexed_indirect(
        &mut self,
        handle: acacia_rhi::BufferHandle,
        offset: u64,
        count: u32,
        stride: u32,
        pipeline: &Option<Arc<NativeRenderPipeline>>,
        state: &PassState,
    ) -> RhiResult<()> {
        let buffer = self.resources.retain_buffer(self.device, handle)?;
        self.bind_draw_state(pipeline, state);
        // SAFETY: core validation checked the complete indexed-indirect range, usage, feature,
        // bound index state, and pipeline; the native buffer remains retained.
        unsafe {
            self.device.owner.raw().cmd_draw_indexed_indirect(
                self.command_buffer,
                buffer.value,
                offset,
                count,
                stride,
            );
        }
        Ok(())
    }

    fn draw_indirect_count(
        &mut self,
        arguments: CountedIndirect,
        pipeline: &Option<Arc<NativeRenderPipeline>>,
        state: &PassState,
    ) -> RhiResult<()> {
        let buffer = self
            .resources
            .retain_buffer(self.device, arguments.buffer)?;
        let count_buffer = self
            .resources
            .retain_buffer(self.device, arguments.count_buffer)?;
        self.bind_draw_state(pipeline, state);
        let stride = if arguments.indexed {
            INDIRECT_INDEXED_DRAW_STRIDE
        } else {
            INDIRECT_DRAW_STRIDE
        };
        // SAFETY: core validation required indirect-count support and checked both retained buffer
        // ranges, draw state, and alignment; the selected entry point matches the device API.
        unsafe {
            // The extension loader exists only below Vulkan 1.2, where the promoted core entry
            // point is absent.
            match self.device.owner.draw_indirect_count() {
                Some(loader) if arguments.indexed => loader.cmd_draw_indexed_indirect_count(
                    self.command_buffer,
                    buffer.value,
                    arguments.offset,
                    count_buffer.value,
                    arguments.count_buffer_offset,
                    arguments.max_count,
                    stride,
                ),
                Some(loader) => loader.cmd_draw_indirect_count(
                    self.command_buffer,
                    buffer.value,
                    arguments.offset,
                    count_buffer.value,
                    arguments.count_buffer_offset,
                    arguments.max_count,
                    stride,
                ),
                None if arguments.indexed => {
                    self.device.owner.raw().cmd_draw_indexed_indirect_count(
                        self.command_buffer,
                        buffer.value,
                        arguments.offset,
                        count_buffer.value,
                        arguments.count_buffer_offset,
                        arguments.max_count,
                        stride,
                    );
                }
                None => self.device.owner.raw().cmd_draw_indirect_count(
                    self.command_buffer,
                    buffer.value,
                    arguments.offset,
                    count_buffer.value,
                    arguments.count_buffer_offset,
                    arguments.max_count,
                    stride,
                ),
            }
        }
        Ok(())
    }

    fn begin_rendering(&self, info: &vk::RenderingInfo<'_>) {
        // SAFETY: dynamic rendering was enabled at device creation; every attachment view and
        // info array remains retained and borrowed until this render scope ends.
        unsafe {
            // The extension loader exists only below Vulkan 1.3, where the promoted core entry
            // point is absent.
            match self.device.owner.dynamic_rendering() {
                Some(loader) => loader.cmd_begin_rendering(self.command_buffer, info),
                None => self
                    .device
                    .owner
                    .raw()
                    .cmd_begin_rendering(self.command_buffer, info),
            }
        }
    }

    fn set_default_dynamic_state(&self, area: vk::Rect2D) {
        let viewport = viewport([
            area.offset.x as f32,
            area.offset.y as f32,
            area.extent.width as f32,
            area.extent.height as f32,
            0.0,
            1.0,
        ]);
        let blend = [0.0; 4];
        // SAFETY: the render area came from validated attachments and all four states are dynamic
        // on every graphics pipeline; these values establish the RHI pass defaults before draws.
        unsafe {
            self.device
                .owner
                .raw()
                .cmd_set_viewport(self.command_buffer, 0, &[viewport]);
            self.device
                .owner
                .raw()
                .cmd_set_scissor(self.command_buffer, 0, &[area]);
            self.device
                .owner
                .raw()
                .cmd_set_blend_constants(self.command_buffer, &blend);
            self.device.owner.raw().cmd_set_stencil_reference(
                self.command_buffer,
                stencil_faces(),
                0,
            );
        }
    }

    fn end_rendering(&self) {
        // SAFETY: begin_rendering opened exactly one active dynamic-rendering scope on this
        // command buffer and no nested scope or pipeline barrier was recorded.
        unsafe {
            match self.device.owner.dynamic_rendering() {
                Some(loader) => loader.cmd_end_rendering(self.command_buffer),
                None => self
                    .device
                    .owner
                    .raw()
                    .cmd_end_rendering(self.command_buffer),
            }
        }
    }
}

pub(super) const fn index_type(format: IndexFormat) -> vk::IndexType {
    match format {
        IndexFormat::Uint16 => vk::IndexType::UINT16,
        IndexFormat::Uint32 => vk::IndexType::UINT32,
    }
}

// The viewport is passed through unchanged. Y is already in Vulkan clip space by the time it
// reaches the rasterizer: the AOT emitter sets `WriterFlags::ADJUST_COORDINATE_SPACE`, so every
// SPIR-V vertex entry point flips gl_Position.y in its epilogue. A negative-height viewport here
// would flip it a second time, inverting the image and reversing the effective face winding.
pub(super) const fn viewport(values: [f32; 6]) -> vk::Viewport {
    let [x, y, width, height, min_depth, max_depth] = values;
    vk::Viewport {
        x,
        y,
        width,
        height,
        min_depth,
        max_depth,
    }
}

pub(super) fn scissor_rect(values: [u32; 4]) -> vk::Rect2D {
    let [x, y, width, height] = values;
    vk::Rect2D {
        offset: vk::Offset2D {
            x: i32::try_from(x).expect("validated Vulkan scissor x fits i32"),
            y: i32::try_from(y).expect("validated Vulkan scissor y fits i32"),
        },
        extent: vk::Extent2D { width, height },
    }
}

fn blend_constants(color: Color) -> [f32; 4] {
    [
        color.r as f32,
        color.g as f32,
        color.b as f32,
        color.a as f32,
    ]
}

const fn stencil_faces() -> vk::StencilFaceFlags {
    vk::StencilFaceFlags::FRONT_AND_BACK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_formats_select_the_matching_vulkan_index_width() {
        assert_eq!(index_type(IndexFormat::Uint16), vk::IndexType::UINT16);
        assert_eq!(index_type(IndexFormat::Uint32), vk::IndexType::UINT32);
    }

    #[test]
    fn viewport_and_scissor_preserve_rhi_top_left_coordinates() {
        // A positive height, not the wgpu-style negative-height flip: the emitted SPIR-V already
        // flips Y, so flipping again here would invert every rendered image.
        let native = viewport([10.0, 20.0, 30.0, 40.0, 0.25, 0.75]);
        assert_eq!(native.x, 10.0);
        assert_eq!(native.y, 20.0);
        assert_eq!(native.width, 30.0);
        assert_eq!(native.height, 40.0);
        assert_eq!(native.min_depth, 0.25);
        assert_eq!(native.max_depth, 0.75);

        let scissor = scissor_rect([2, 3, 100, 200]);
        assert_eq!(scissor.offset, vk::Offset2D { x: 2, y: 3 });
        assert_eq!(
            scissor.extent,
            vk::Extent2D {
                width: 100,
                height: 200
            }
        );
    }

    #[test]
    fn blend_constants_and_stencil_references_preserve_rhi_values() {
        assert_eq!(
            blend_constants(Color {
                r: 0.1,
                g: 0.2,
                b: 0.3,
                a: 0.4,
            }),
            [0.1, 0.2, 0.3, 0.4]
        );
        assert_eq!(stencil_faces(), vk::StencilFaceFlags::FRONT_AND_BACK);
    }
}
