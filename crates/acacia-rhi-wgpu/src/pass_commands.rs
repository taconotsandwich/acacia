use std::ops::Range;

use acacia_rhi::{BufferSlice, ComputeCommand, RenderCommand, RhiError, RhiResult};

use crate::{
    device::{
        NativeBindGroup, NativeBuffer, NativeComputePipeline, NativeRenderPipeline, WgpuDevice,
    },
    pipelines::index_format,
};

pub(crate) enum ResolvedRenderCommand {
    SetPipeline(NativeRenderPipeline),
    SetBindGroup {
        index: u32,
        bind_group: NativeBindGroup,
        dynamic_offsets: Vec<u32>,
    },
    SetVertexBuffer {
        slot: u32,
        slice: PreparedSlice,
    },
    SetIndexBuffer {
        slice: PreparedSlice,
        format: wgpu::IndexFormat,
    },
    SetViewport {
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        min_depth: f32,
        max_depth: f32,
    },
    SetScissorRect {
        x: u32,
        y: u32,
        width: u32,
        height: u32,
    },
    SetBlendConstant(wgpu::Color),
    SetStencilReference(u32),
    SetImmediates {
        offset: u32,
        data: Vec<u8>,
    },
    BeginOcclusionQuery(u32),
    EndOcclusionQuery,
    Draw {
        vertices: Range<u32>,
        instances: Range<u32>,
    },
    DrawIndexed {
        indices: Range<u32>,
        base_vertex: i32,
        instances: Range<u32>,
    },
    DrawIndirect {
        buffer: NativeBuffer,
        offset: u64,
    },
    DrawIndexedIndirect {
        buffer: NativeBuffer,
        offset: u64,
    },
    MultiDrawIndirect {
        buffer: NativeBuffer,
        offset: u64,
        count: u32,
    },
    MultiDrawIndexedIndirect {
        buffer: NativeBuffer,
        offset: u64,
        count: u32,
    },
    MultiDrawIndirectCount {
        buffer: NativeBuffer,
        offset: u64,
        count_buffer: NativeBuffer,
        count_buffer_offset: u64,
        max_count: u32,
    },
    MultiDrawIndexedIndirectCount {
        buffer: NativeBuffer,
        offset: u64,
        count_buffer: NativeBuffer,
        count_buffer_offset: u64,
        max_count: u32,
    },
}

pub(crate) enum ResolvedComputeCommand {
    SetPipeline(NativeComputePipeline),
    SetBindGroup {
        index: u32,
        bind_group: NativeBindGroup,
        dynamic_offsets: Vec<u32>,
    },
    SetImmediates {
        offset: u32,
        data: Vec<u8>,
    },
    Dispatch([u32; 3]),
    DispatchIndirect {
        buffer: NativeBuffer,
        offset: u64,
    },
}

pub(crate) fn resolve_render_commands(
    owner: &WgpuDevice,
    commands: Vec<RenderCommand>,
) -> RhiResult<Vec<ResolvedRenderCommand>> {
    commands
        .into_iter()
        .map(|command| resolve_render_command(owner, command))
        .collect()
}

pub(crate) fn resolve_compute_commands(
    owner: &WgpuDevice,
    commands: Vec<ComputeCommand>,
) -> RhiResult<Vec<ResolvedComputeCommand>> {
    commands
        .into_iter()
        .map(|command| resolve_compute_command(owner, command))
        .collect()
}

pub(crate) fn encode_render_commands<'a>(
    pass: &mut wgpu::RenderPass<'a>,
    commands: &'a [ResolvedRenderCommand],
) {
    for command in commands {
        match command {
            ResolvedRenderCommand::SetPipeline(value) => pass.set_pipeline(&value.value),
            ResolvedRenderCommand::SetBindGroup {
                index,
                bind_group,
                dynamic_offsets,
            } => pass.set_bind_group(*index, &bind_group.value, dynamic_offsets),
            ResolvedRenderCommand::SetVertexBuffer { slot, slice } => {
                pass.set_vertex_buffer(*slot, slice.buffer.value.slice(slice.range.clone()));
            }
            ResolvedRenderCommand::SetIndexBuffer { slice, format } => {
                pass.set_index_buffer(slice.buffer.value.slice(slice.range.clone()), *format);
            }
            ResolvedRenderCommand::SetViewport {
                x,
                y,
                width,
                height,
                min_depth,
                max_depth,
            } => pass.set_viewport(*x, *y, *width, *height, *min_depth, *max_depth),
            ResolvedRenderCommand::SetScissorRect {
                x,
                y,
                width,
                height,
            } => pass.set_scissor_rect(*x, *y, *width, *height),
            ResolvedRenderCommand::SetBlendConstant(value) => pass.set_blend_constant(*value),
            ResolvedRenderCommand::SetStencilReference(value) => {
                pass.set_stencil_reference(*value);
            }
            ResolvedRenderCommand::SetImmediates { offset, data } => {
                pass.set_immediates(*offset, data);
            }
            ResolvedRenderCommand::BeginOcclusionQuery(index) => {
                pass.begin_occlusion_query(*index);
            }
            ResolvedRenderCommand::EndOcclusionQuery => pass.end_occlusion_query(),
            ResolvedRenderCommand::Draw {
                vertices,
                instances,
            } => pass.draw(vertices.clone(), instances.clone()),
            ResolvedRenderCommand::DrawIndexed {
                indices,
                base_vertex,
                instances,
            } => pass.draw_indexed(indices.clone(), *base_vertex, instances.clone()),
            ResolvedRenderCommand::DrawIndirect { buffer, offset } => {
                pass.draw_indirect(&buffer.value, *offset);
            }
            ResolvedRenderCommand::DrawIndexedIndirect { buffer, offset } => {
                pass.draw_indexed_indirect(&buffer.value, *offset);
            }
            ResolvedRenderCommand::MultiDrawIndirect {
                buffer,
                offset,
                count,
            } => pass.multi_draw_indirect(&buffer.value, *offset, *count),
            ResolvedRenderCommand::MultiDrawIndexedIndirect {
                buffer,
                offset,
                count,
            } => pass.multi_draw_indexed_indirect(&buffer.value, *offset, *count),
            ResolvedRenderCommand::MultiDrawIndirectCount {
                buffer,
                offset,
                count_buffer,
                count_buffer_offset,
                max_count,
            } => pass.multi_draw_indirect_count(
                &buffer.value,
                *offset,
                &count_buffer.value,
                *count_buffer_offset,
                *max_count,
            ),
            ResolvedRenderCommand::MultiDrawIndexedIndirectCount {
                buffer,
                offset,
                count_buffer,
                count_buffer_offset,
                max_count,
            } => pass.multi_draw_indexed_indirect_count(
                &buffer.value,
                *offset,
                &count_buffer.value,
                *count_buffer_offset,
                *max_count,
            ),
        }
    }
}

pub(crate) fn encode_compute_commands<'a>(
    pass: &mut wgpu::ComputePass<'a>,
    commands: &'a [ResolvedComputeCommand],
) {
    for command in commands {
        match command {
            ResolvedComputeCommand::SetPipeline(value) => pass.set_pipeline(&value.value),
            ResolvedComputeCommand::SetBindGroup {
                index,
                bind_group,
                dynamic_offsets,
            } => pass.set_bind_group(*index, &bind_group.value, dynamic_offsets),
            ResolvedComputeCommand::SetImmediates { offset, data } => {
                pass.set_immediates(*offset, data);
            }
            ResolvedComputeCommand::Dispatch(size) => {
                pass.dispatch_workgroups(size[0], size[1], size[2]);
            }
            ResolvedComputeCommand::DispatchIndirect { buffer, offset } => {
                pass.dispatch_workgroups_indirect(&buffer.value, *offset);
            }
        }
    }
}

pub(crate) struct PreparedSlice {
    buffer: NativeBuffer,
    range: Range<u64>,
}

fn resolve_render_command(
    owner: &WgpuDevice,
    command: RenderCommand,
) -> RhiResult<ResolvedRenderCommand> {
    Ok(match command {
        RenderCommand::SetPipeline(handle) => {
            ResolvedRenderCommand::SetPipeline(owner.render_pipelines.lock().get_cloned(handle)?)
        }
        RenderCommand::SetBindGroup {
            index,
            bind_group,
            dynamic_offsets,
        } => ResolvedRenderCommand::SetBindGroup {
            index,
            bind_group: resolve_bind_group(owner, bind_group, dynamic_offsets.len())?,
            dynamic_offsets,
        },
        RenderCommand::SetVertexBuffer { slot, slice } => ResolvedRenderCommand::SetVertexBuffer {
            slot,
            slice: resolve_slice(owner, slice)?,
        },
        RenderCommand::SetIndexBuffer { slice, format } => ResolvedRenderCommand::SetIndexBuffer {
            slice: resolve_slice(owner, slice)?,
            format: index_format(format),
        },
        RenderCommand::SetViewport {
            x,
            y,
            width,
            height,
            min_depth,
            max_depth,
        } => ResolvedRenderCommand::SetViewport {
            x,
            y,
            width,
            height,
            min_depth,
            max_depth,
        },
        RenderCommand::SetScissorRect {
            x,
            y,
            width,
            height,
        } => ResolvedRenderCommand::SetScissorRect {
            x,
            y,
            width,
            height,
        },
        RenderCommand::SetBlendConstant(color) => {
            ResolvedRenderCommand::SetBlendConstant(color_value(color))
        }
        RenderCommand::SetStencilReference(value) => {
            ResolvedRenderCommand::SetStencilReference(value)
        }
        RenderCommand::SetImmediateData { offset, data } => {
            ResolvedRenderCommand::SetImmediates { offset, data }
        }
        RenderCommand::BeginOcclusionQuery(index) => {
            ResolvedRenderCommand::BeginOcclusionQuery(index)
        }
        RenderCommand::EndOcclusionQuery => ResolvedRenderCommand::EndOcclusionQuery,
        RenderCommand::Draw {
            vertices,
            instances,
        } => ResolvedRenderCommand::Draw {
            vertices,
            instances,
        },
        RenderCommand::DrawIndexed {
            indices,
            base_vertex,
            instances,
        } => ResolvedRenderCommand::DrawIndexed {
            indices,
            base_vertex,
            instances,
        },
        RenderCommand::DrawIndirect { buffer, offset } => ResolvedRenderCommand::DrawIndirect {
            buffer: indirect_buffer(owner, buffer)?,
            offset,
        },
        RenderCommand::DrawIndexedIndirect { buffer, offset } => {
            ResolvedRenderCommand::DrawIndexedIndirect {
                buffer: indirect_buffer(owner, buffer)?,
                offset,
            }
        }
        RenderCommand::MultiDrawIndirect {
            buffer,
            offset,
            count,
        } => ResolvedRenderCommand::MultiDrawIndirect {
            buffer: indirect_buffer(owner, buffer)?,
            offset,
            count,
        },
        RenderCommand::MultiDrawIndexedIndirect {
            buffer,
            offset,
            count,
        } => ResolvedRenderCommand::MultiDrawIndexedIndirect {
            buffer: indirect_buffer(owner, buffer)?,
            offset,
            count,
        },
        RenderCommand::MultiDrawIndirectCount {
            buffer,
            offset,
            count_buffer,
            count_buffer_offset,
            max_count,
        } => ResolvedRenderCommand::MultiDrawIndirectCount {
            buffer: indirect_buffer(owner, buffer)?,
            offset,
            count_buffer: indirect_buffer(owner, count_buffer)?,
            count_buffer_offset,
            max_count,
        },
        RenderCommand::MultiDrawIndexedIndirectCount {
            buffer,
            offset,
            count_buffer,
            count_buffer_offset,
            max_count,
        } => ResolvedRenderCommand::MultiDrawIndexedIndirectCount {
            buffer: indirect_buffer(owner, buffer)?,
            offset,
            count_buffer: indirect_buffer(owner, count_buffer)?,
            count_buffer_offset,
            max_count,
        },
    })
}

fn resolve_compute_command(
    owner: &WgpuDevice,
    command: ComputeCommand,
) -> RhiResult<ResolvedComputeCommand> {
    Ok(match command {
        ComputeCommand::SetPipeline(handle) => {
            ResolvedComputeCommand::SetPipeline(owner.compute_pipelines.lock().get_cloned(handle)?)
        }
        ComputeCommand::SetBindGroup {
            index,
            bind_group,
            dynamic_offsets,
        } => ResolvedComputeCommand::SetBindGroup {
            index,
            bind_group: resolve_bind_group(owner, bind_group, dynamic_offsets.len())?,
            dynamic_offsets,
        },
        ComputeCommand::SetImmediateData { offset, data } => {
            ResolvedComputeCommand::SetImmediates { offset, data }
        }
        ComputeCommand::DispatchWorkgroups(size) => ResolvedComputeCommand::Dispatch(size),
        ComputeCommand::DispatchWorkgroupsIndirect { buffer, offset } => {
            ResolvedComputeCommand::DispatchIndirect {
                buffer: indirect_buffer(owner, buffer)?,
                offset,
            }
        }
    })
}

fn resolve_slice(owner: &WgpuDevice, slice: BufferSlice) -> RhiResult<PreparedSlice> {
    let buffer = owner.buffers.lock().get_cloned(slice.buffer)?;
    let end = match slice.size {
        Some(size) => slice
            .offset
            .checked_add(size)
            .ok_or_else(|| invalid("buffer slice range overflows"))?,
        None => buffer.descriptor.size,
    };
    if slice.offset >= buffer.descriptor.size || end <= slice.offset || end > buffer.descriptor.size
    {
        return Err(invalid("buffer slice is out of bounds"));
    }
    Ok(PreparedSlice {
        buffer,
        range: slice.offset..end,
    })
}

fn indirect_buffer(
    owner: &WgpuDevice,
    handle: acacia_rhi::BufferHandle,
) -> RhiResult<NativeBuffer> {
    let buffer = owner.buffers.lock().get_cloned(handle)?;
    if !buffer
        .descriptor
        .usage
        .contains(acacia_rhi::BufferUsages::INDIRECT)
    {
        return Err(RhiError::UsageMismatch {
            reason: "indirect command buffer lacks INDIRECT usage".into(),
        });
    }
    Ok(buffer)
}

fn resolve_bind_group(
    owner: &WgpuDevice,
    handle: acacia_rhi::BindGroupHandle,
    dynamic_offset_count: usize,
) -> RhiResult<NativeBindGroup> {
    let bind_group = owner.bind_groups.lock().get_cloned(handle)?;
    if bind_group.dynamic_bindings.len() != dynamic_offset_count {
        return Err(invalid(
            "dynamic offset count differs from the bind group layout",
        ));
    }
    Ok(bind_group)
}

fn color_value(value: acacia_rhi::Color) -> wgpu::Color {
    wgpu::Color {
        r: value.r,
        g: value.g,
        b: value.b,
        a: value.a,
    }
}

fn invalid(reason: impl Into<String>) -> RhiError {
    RhiError::InvalidDescriptor {
        object: "compiled frame",
        reason: reason.into(),
    }
}
