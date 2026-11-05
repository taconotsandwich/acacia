use std::collections::BTreeMap;

use crate::{
    BufferHandle, BufferSlice, LoadOp, RenderCommand, RenderPassDescriptor, RenderPassPacket,
    RenderPipelineHandle, RhiResult, TextureAspect,
};

use super::{
    AccessPlan, BufferRange, BufferUse, CommandPosition, CommandSite, SubmissionCatalog,
    TextureAccess, TextureUse,
    bindings::{BoundBindGroups, collect_bind_group_accesses, set_bind_group},
};

/// Byte width of one indirect draw argument record, and of one indexed record.
const INDIRECT_DRAW_STRIDE: u64 = 16;
const INDIRECT_INDEXED_DRAW_STRIDE: u64 = 20;
/// An indirect count is a single `u32`.
const INDIRECT_COUNT_SIZE: u64 = 4;

pub(super) fn collect_render_accesses(
    operation: usize,
    packet: &RenderPassPacket,
    catalog: &dyn SubmissionCatalog,
    plan: &mut AccessPlan,
) -> RhiResult<()> {
    collect_primary_attachment_accesses(
        CommandPosition {
            operation,
            site: CommandSite::PassBegin,
        },
        &packet.descriptor,
        catalog,
        plan,
    )?;

    let mut state = RenderAccessState {
        pipeline: None,
        bind_groups: BoundBindGroups::new(),
        vertex_buffers: BTreeMap::new(),
        index_buffer: None,
    };
    for (command_index, command) in packet.commands.iter().enumerate() {
        let position = CommandPosition {
            operation,
            site: CommandSite::Command(command_index),
        };
        match command {
            RenderCommand::SetPipeline(pipeline) => state.pipeline = Some(*pipeline),
            RenderCommand::SetBindGroup {
                index,
                bind_group,
                dynamic_offsets,
            } => set_bind_group(&mut state.bind_groups, *index, *bind_group, dynamic_offsets),
            RenderCommand::SetVertexBuffer { slot, slice } => {
                state.vertex_buffers.insert(*slot, *slice);
            }
            RenderCommand::SetIndexBuffer { slice, format: _ } => {
                state.index_buffer = Some(*slice);
            }
            RenderCommand::SetViewport {
                x: _,
                y: _,
                width: _,
                height: _,
                min_depth: _,
                max_depth: _,
            }
            | RenderCommand::SetScissorRect {
                x: _,
                y: _,
                width: _,
                height: _,
            }
            | RenderCommand::SetBlendConstant(_)
            | RenderCommand::SetStencilReference(_)
            | RenderCommand::BeginOcclusionQuery(_)
            | RenderCommand::EndOcclusionQuery => {}
            RenderCommand::SetImmediateData { offset: _, data: _ } => {
                // Immediate bytes are inline state, so they name no buffer or texture.
            }
            RenderCommand::Draw {
                vertices: _,
                instances: _,
            } => state.collect_draw(position, false, catalog, plan)?,
            RenderCommand::DrawIndexed {
                indices: _,
                base_vertex: _,
                instances: _,
            } => state.collect_draw(position, true, catalog, plan)?,
            RenderCommand::DrawIndirect { buffer, offset } => {
                state.collect_draw(position, false, catalog, plan)?;
                plan.push_buffer(
                    position,
                    *buffer,
                    BufferRange {
                        offset: *offset,
                        size: Some(INDIRECT_DRAW_STRIDE),
                    },
                    BufferUse::IndirectRead,
                    catalog,
                )?;
            }
            RenderCommand::DrawIndexedIndirect { buffer, offset } => {
                state.collect_draw(position, true, catalog, plan)?;
                plan.push_buffer(
                    position,
                    *buffer,
                    BufferRange {
                        offset: *offset,
                        size: Some(INDIRECT_INDEXED_DRAW_STRIDE),
                    },
                    BufferUse::IndirectRead,
                    catalog,
                )?;
            }
            RenderCommand::MultiDrawIndirect {
                buffer,
                offset,
                count,
            } => {
                state.collect_draw(position, false, catalog, plan)?;
                plan.push_buffer(
                    position,
                    *buffer,
                    BufferRange {
                        offset: *offset,
                        size: Some(u64::from(*count) * INDIRECT_DRAW_STRIDE),
                    },
                    BufferUse::IndirectRead,
                    catalog,
                )?;
            }
            RenderCommand::MultiDrawIndexedIndirect {
                buffer,
                offset,
                count,
            } => {
                state.collect_draw(position, true, catalog, plan)?;
                plan.push_buffer(
                    position,
                    *buffer,
                    BufferRange {
                        offset: *offset,
                        size: Some(u64::from(*count) * INDIRECT_INDEXED_DRAW_STRIDE),
                    },
                    BufferUse::IndirectRead,
                    catalog,
                )?;
            }
            RenderCommand::MultiDrawIndirectCount {
                buffer,
                offset,
                count_buffer,
                count_buffer_offset,
                max_count,
            } => {
                state.collect_draw(position, false, catalog, plan)?;
                push_counted_indirect(
                    position,
                    CountedIndirect {
                        buffer: *buffer,
                        offset: *offset,
                        count_buffer: *count_buffer,
                        count_buffer_offset: *count_buffer_offset,
                        max_count: *max_count,
                        stride: INDIRECT_DRAW_STRIDE,
                    },
                    catalog,
                    plan,
                )?;
            }
            RenderCommand::MultiDrawIndexedIndirectCount {
                buffer,
                offset,
                count_buffer,
                count_buffer_offset,
                max_count,
            } => {
                state.collect_draw(position, true, catalog, plan)?;
                push_counted_indirect(
                    position,
                    CountedIndirect {
                        buffer: *buffer,
                        offset: *offset,
                        count_buffer: *count_buffer,
                        count_buffer_offset: *count_buffer_offset,
                        max_count: *max_count,
                        stride: INDIRECT_INDEXED_DRAW_STRIDE,
                    },
                    catalog,
                    plan,
                )?;
            }
        }
    }

    collect_resolve_target_accesses(
        CommandPosition {
            operation,
            site: CommandSite::PassEnd,
        },
        &packet.descriptor,
        catalog,
        plan,
    )
}

struct RenderAccessState {
    pipeline: Option<RenderPipelineHandle>,
    bind_groups: BoundBindGroups,
    vertex_buffers: BTreeMap<u32, BufferSlice>,
    index_buffer: Option<BufferSlice>,
}

impl RenderAccessState {
    fn collect_draw(
        &self,
        position: CommandPosition,
        indexed: bool,
        catalog: &dyn SubmissionCatalog,
        plan: &mut AccessPlan,
    ) -> RhiResult<()> {
        if let Some(handle) = self.pipeline {
            let pipeline = catalog.resolve_render_pipeline(handle)?;
            collect_bind_group_accesses(
                position,
                &pipeline.descriptor.bind_group_layouts,
                &self.bind_groups,
                catalog,
                plan,
            )?;
            for slot in 0..pipeline.descriptor.vertex.buffers.len() {
                let Some(slice) = self.vertex_buffers.get(&(slot as u32)) else {
                    continue;
                };
                plan.push_buffer(
                    position,
                    slice.buffer,
                    BufferRange {
                        offset: slice.offset,
                        size: slice.size,
                    },
                    BufferUse::VertexRead,
                    catalog,
                )?;
            }
        }
        if indexed {
            if let Some(slice) = self.index_buffer {
                plan.push_buffer(
                    position,
                    slice.buffer,
                    BufferRange {
                        offset: slice.offset,
                        size: slice.size,
                    },
                    BufferUse::IndexRead,
                    catalog,
                )?;
            }
        }
        Ok(())
    }
}

struct CountedIndirect {
    buffer: BufferHandle,
    offset: u64,
    count_buffer: BufferHandle,
    count_buffer_offset: u64,
    max_count: u32,
    stride: u64,
}

fn push_counted_indirect(
    position: CommandPosition,
    arguments: CountedIndirect,
    catalog: &dyn SubmissionCatalog,
    plan: &mut AccessPlan,
) -> RhiResult<()> {
    plan.push_buffer(
        position,
        arguments.buffer,
        BufferRange {
            offset: arguments.offset,
            size: Some(u64::from(arguments.max_count) * arguments.stride),
        },
        BufferUse::IndirectRead,
        catalog,
    )?;
    plan.push_buffer(
        position,
        arguments.count_buffer,
        BufferRange {
            offset: arguments.count_buffer_offset,
            size: Some(INDIRECT_COUNT_SIZE),
        },
        BufferUse::IndirectRead,
        catalog,
    )
}

fn collect_primary_attachment_accesses(
    position: CommandPosition,
    descriptor: &RenderPassDescriptor,
    catalog: &dyn SubmissionCatalog,
    plan: &mut AccessPlan,
) -> RhiResult<()> {
    for attachment in descriptor.color_attachments.iter().flatten() {
        let view = catalog.resolve_texture_view(attachment.view)?;
        let usage = match attachment.ops.load {
            LoadOp::Load => TextureUse::ColorAttachmentReadWrite,
            LoadOp::Clear(_color) => TextureUse::ColorAttachmentWrite,
        };
        plan.textures.push(TextureAccess {
            position,
            texture: view.texture,
            range: view.range,
            aspect: view.aspect,
            usage,
        });
    }
    if let Some(attachment) = descriptor.depth_stencil_attachment {
        let view = catalog.resolve_texture_view(attachment.view)?;
        let selected_depth =
            view.format.has_depth_aspect() && view.aspect != TextureAspect::StencilOnly;
        let selected_stencil =
            view.format.has_stencil_aspect() && view.aspect != TextureAspect::DepthOnly;
        if selected_depth {
            let usage = match attachment.depth_ops {
                Some(_ops) => TextureUse::DepthStencilAttachmentWrite,
                None => TextureUse::DepthStencilAttachmentReadOnly,
            };
            plan.textures.push(TextureAccess {
                position,
                texture: view.texture,
                range: view.range,
                aspect: TextureAspect::DepthOnly,
                usage,
            });
        }
        if selected_stencil {
            let usage = match attachment.stencil_ops {
                Some(_ops) => TextureUse::DepthStencilAttachmentWrite,
                None => TextureUse::DepthStencilAttachmentReadOnly,
            };
            plan.textures.push(TextureAccess {
                position,
                texture: view.texture,
                range: view.range,
                aspect: TextureAspect::StencilOnly,
                usage,
            });
        }
    }
    // `timestamp_writes` and `occlusion_query_set` name a query set, which is neither a
    // buffer nor a texture, so they contribute nothing here. The buffer a query set is
    // later resolved into is named by `TransferCommand::ResolveQuerySet` instead.
    Ok(())
}

fn collect_resolve_target_accesses(
    position: CommandPosition,
    descriptor: &RenderPassDescriptor,
    catalog: &dyn SubmissionCatalog,
    plan: &mut AccessPlan,
) -> RhiResult<()> {
    for attachment in descriptor.color_attachments.iter().flatten() {
        let Some(target) = attachment.resolve_target else {
            continue;
        };
        let target = catalog.resolve_texture_view(target)?;
        plan.textures.push(TextureAccess {
            position,
            texture: target.texture,
            range: target.range,
            aspect: target.aspect,
            usage: TextureUse::ResolveDestination,
        });
    }
    Ok(())
}
