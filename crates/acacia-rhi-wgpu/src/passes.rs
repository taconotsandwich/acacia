use std::num::NonZeroU32;

use acacia_rhi::{
    AttachmentOps, Color, ComputePassPacket, LoadOp, RenderPassPacket, RhiError, RhiResult,
    StoreOp, TimestampWrites,
};

use crate::{
    device::{NativeQuerySet, NativeTextureView, WgpuDevice},
    pass_commands::{
        encode_compute_commands, encode_render_commands, resolve_compute_commands,
        resolve_render_commands,
    },
};

pub(crate) fn encode_render(
    owner: &WgpuDevice,
    encoder: &mut wgpu::CommandEncoder,
    packet: RenderPassPacket,
) -> RhiResult<()> {
    let colors: RhiResult<Vec<_>> = packet
        .descriptor
        .color_attachments
        .iter()
        .map(|attachment| {
            attachment
                .map(|attachment| {
                    let view = owner.texture_views.lock().get_cloned(attachment.view)?;
                    let resolve = attachment
                        .resolve_target
                        .map(|handle| owner.texture_views.lock().get_cloned(handle))
                        .transpose()?;
                    Ok::<_, RhiError>(PreparedColor {
                        view,
                        resolve,
                        ops: attachment.ops,
                    })
                })
                .transpose()
        })
        .collect();
    let colors = colors?;
    let native_colors: Vec<_> = colors
        .iter()
        .map(|attachment| {
            attachment
                .as_ref()
                .map(|attachment| wgpu::RenderPassColorAttachment {
                    view: &attachment.view.value,
                    depth_slice: None,
                    resolve_target: attachment.resolve.as_ref().map(|view| &view.value),
                    ops: color_operations(attachment.ops),
                })
        })
        .collect();
    let depth = packet
        .descriptor
        .depth_stencil_attachment
        .map(|attachment| {
            let view = owner.texture_views.lock().get_cloned(attachment.view)?;
            Ok::<_, RhiError>(PreparedDepth {
                view,
                depth_ops: attachment.depth_ops,
                stencil_ops: attachment.stencil_ops,
            })
        })
        .transpose()?;
    let timestamp = packet
        .descriptor
        .timestamp_writes
        .map(|writes| resolve_timestamps(owner, writes))
        .transpose()?;
    let occlusion = packet
        .descriptor
        .occlusion_query_set
        .map(|handle| owner.query_sets.lock().get_cloned(handle))
        .transpose()?;
    let commands = resolve_render_commands(owner, packet.commands)?;
    let native_depth = depth
        .as_ref()
        .map(|attachment| wgpu::RenderPassDepthStencilAttachment {
            view: &attachment.view.value,
            depth_ops: attachment.depth_ops.map(scalar_operations),
            stencil_ops: attachment.stencil_ops.map(scalar_operations),
        });
    let native_timestamp = timestamp
        .as_ref()
        .map(|writes| wgpu::RenderPassTimestampWrites {
            query_set: &writes.query.value,
            beginning_of_pass_write_index: writes.beginning,
            end_of_pass_write_index: writes.end,
        });
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: packet.descriptor.label.as_deref(),
        color_attachments: &native_colors,
        depth_stencil_attachment: native_depth,
        timestamp_writes: native_timestamp,
        occlusion_query_set: occlusion.as_ref().map(|query| &query.value),
        multiview_mask: packet.descriptor.multiview_mask.and_then(NonZeroU32::new),
    });
    encode_render_commands(&mut pass, &commands);
    Ok(())
}

pub(crate) fn encode_compute(
    owner: &WgpuDevice,
    encoder: &mut wgpu::CommandEncoder,
    packet: ComputePassPacket,
) -> RhiResult<()> {
    let timestamp = packet
        .timestamp_writes
        .map(|writes| resolve_timestamps(owner, writes))
        .transpose()?;
    let commands = resolve_compute_commands(owner, packet.commands)?;
    let native_timestamp = timestamp
        .as_ref()
        .map(|writes| wgpu::ComputePassTimestampWrites {
            query_set: &writes.query.value,
            beginning_of_pass_write_index: writes.beginning,
            end_of_pass_write_index: writes.end,
        });
    let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
        label: packet.label.as_deref(),
        timestamp_writes: native_timestamp,
    });
    encode_compute_commands(&mut pass, &commands);
    Ok(())
}

struct PreparedColor {
    view: NativeTextureView,
    resolve: Option<NativeTextureView>,
    ops: AttachmentOps<Color>,
}

struct PreparedDepth {
    view: NativeTextureView,
    depth_ops: Option<AttachmentOps<f32>>,
    stencil_ops: Option<AttachmentOps<u32>>,
}

struct PreparedTimestamps {
    query: NativeQuerySet,
    beginning: Option<u32>,
    end: Option<u32>,
}

fn resolve_timestamps(
    owner: &WgpuDevice,
    writes: TimestampWrites,
) -> RhiResult<PreparedTimestamps> {
    let query = owner.query_sets.lock().get_cloned(writes.query_set)?;
    if query.descriptor.ty != acacia_rhi::QueryType::Timestamp {
        return Err(invalid(
            "timestamp writes reference a non-timestamp query set",
        ));
    }
    for index in [writes.beginning_of_pass, writes.end_of_pass]
        .into_iter()
        .flatten()
    {
        if index >= query.descriptor.count {
            return Err(invalid("timestamp query index is out of bounds"));
        }
    }
    Ok(PreparedTimestamps {
        query,
        beginning: writes.beginning_of_pass,
        end: writes.end_of_pass,
    })
}

fn color_operations(value: AttachmentOps<Color>) -> wgpu::Operations<wgpu::Color> {
    wgpu::Operations {
        load: match value.load {
            LoadOp::Load => wgpu::LoadOp::Load,
            LoadOp::Clear(color) => wgpu::LoadOp::Clear(wgpu::Color {
                r: color.r,
                g: color.g,
                b: color.b,
                a: color.a,
            }),
        },
        store: store_op(value.store),
    }
}

fn scalar_operations<T: Copy>(value: AttachmentOps<T>) -> wgpu::Operations<T> {
    wgpu::Operations {
        load: match value.load {
            LoadOp::Load => wgpu::LoadOp::Load,
            LoadOp::Clear(value) => wgpu::LoadOp::Clear(value),
        },
        store: store_op(value.store),
    }
}

fn store_op(value: StoreOp) -> wgpu::StoreOp {
    match value {
        StoreOp::Store => wgpu::StoreOp::Store,
        StoreOp::Discard => wgpu::StoreOp::Discard,
    }
}

fn invalid(reason: impl Into<String>) -> RhiError {
    RhiError::InvalidDescriptor {
        object: "compiled frame",
        reason: reason.into(),
    }
}
