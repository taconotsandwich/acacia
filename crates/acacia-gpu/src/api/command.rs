use std::collections::HashSet;
use std::num::NonZeroU32;
use std::ops::Range;

use super::{
    BindGroup, Buffer, Color, ComputePipeline, Extent3d, Origin3d, QuerySet, RenderPipeline,
    Texture, TextureAspect, TextureView,
};

pub use acacia_rhi::{LoadOp, QueryType, StoreOp};

mod pass;

pub use pass::{ComputePass, RenderPass};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Operations<T> {
    pub load: LoadOp<T>,
    pub store: StoreOp,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct CommandEncoderDescriptor<'a> {
    pub label: Option<&'a str>,
}

#[derive(Debug, Clone, Copy)]
pub struct RenderPassTimestampWrites<'a> {
    pub query_set: &'a QuerySet,
    pub beginning_of_pass_write_index: Option<u32>,
    pub end_of_pass_write_index: Option<u32>,
}

#[derive(Debug, Clone, Copy)]
pub struct ComputePassTimestampWrites<'a> {
    pub query_set: &'a QuerySet,
    pub beginning_of_pass_write_index: Option<u32>,
    pub end_of_pass_write_index: Option<u32>,
}

#[derive(Debug, Clone, Copy)]
pub struct RenderPassColorAttachment<'a> {
    pub view: &'a TextureView,
    pub depth_slice: Option<u32>,
    pub resolve_target: Option<&'a TextureView>,
    pub ops: Operations<Color>,
}

#[derive(Debug, Clone, Copy)]
pub struct RenderPassDepthStencilAttachment<'a> {
    pub view: &'a TextureView,
    pub depth_ops: Option<Operations<f32>>,
    pub stencil_ops: Option<Operations<u32>>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RenderPassDescriptor<'a> {
    pub label: Option<&'a str>,
    pub color_attachments: &'a [Option<RenderPassColorAttachment<'a>>],
    pub depth_stencil_attachment: Option<RenderPassDepthStencilAttachment<'a>>,
    pub timestamp_writes: Option<RenderPassTimestampWrites<'a>>,
    pub occlusion_query_set: Option<&'a QuerySet>,
    pub multiview_mask: Option<NonZeroU32>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ComputePassDescriptor<'a> {
    pub label: Option<&'a str>,
    pub timestamp_writes: Option<ComputePassTimestampWrites<'a>>,
}

#[derive(Debug, Clone, Copy)]
pub struct QuerySetDescriptor<'a> {
    pub label: Option<&'a str>,
    pub ty: QueryType,
    pub count: u32,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct TexelCopyBufferLayout {
    pub offset: u64,
    pub bytes_per_row: Option<u32>,
    pub rows_per_image: Option<u32>,
}

impl TexelCopyBufferLayout {
    pub(crate) fn to_rhi(self) -> acacia_rhi::BufferDataLayout {
        acacia_rhi::BufferDataLayout {
            offset: self.offset,
            bytes_per_row: self.bytes_per_row,
            rows_per_image: self.rows_per_image,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TexelCopyTextureInfo<'a> {
    pub texture: &'a Texture,
    pub mip_level: u32,
    pub origin: Origin3d,
    pub aspect: TextureAspect,
}

impl TexelCopyTextureInfo<'_> {
    pub(crate) fn to_rhi(self) -> acacia_rhi::TextureCopyView {
        acacia_rhi::TextureCopyView {
            texture: self.texture.raw(),
            mip_level: self.mip_level,
            origin: self.origin,
            aspect: self.aspect,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TexelCopyBufferInfo<'a> {
    pub buffer: &'a Buffer,
    pub layout: TexelCopyBufferLayout,
}

impl TexelCopyBufferInfo<'_> {
    fn to_rhi(self) -> acacia_rhi::BufferTextureCopyView {
        acacia_rhi::BufferTextureCopyView {
            buffer: self.buffer.raw(),
            layout: self.layout.to_rhi(),
        }
    }
}

#[allow(dead_code)]
#[derive(Debug)]
enum CommandResource {
    BindGroup(BindGroup),
    Buffer(Buffer),
    ComputePipeline(ComputePipeline),
    QuerySet(QuerySet),
    RenderPipeline(RenderPipeline),
    Texture(Texture),
    TextureView(TextureView),
}

#[derive(Debug, Default)]
pub(crate) struct CommandResources {
    handles: HashSet<acacia_rhi::ObjectHandle>,
    leases: Vec<CommandResource>,
}

impl CommandResources {
    fn retain(&mut self, handle: acacia_rhi::ObjectHandle, resource: CommandResource) {
        if self.handles.insert(handle) {
            self.leases.push(resource);
        }
    }

    fn retain_bind_group(&mut self, value: &BindGroup) {
        self.retain(
            acacia_rhi::ObjectHandle::BindGroup(value.raw()),
            CommandResource::BindGroup(value.clone()),
        );
    }

    fn retain_buffer(&mut self, value: &Buffer) {
        self.retain(
            acacia_rhi::ObjectHandle::Buffer(value.raw()),
            CommandResource::Buffer(value.clone()),
        );
    }

    fn retain_compute_pipeline(&mut self, value: &ComputePipeline) {
        self.retain(
            acacia_rhi::ObjectHandle::ComputePipeline(value.raw()),
            CommandResource::ComputePipeline(value.clone()),
        );
    }

    fn retain_query_set(&mut self, value: &QuerySet) {
        self.retain(
            acacia_rhi::ObjectHandle::QuerySet(value.raw()),
            CommandResource::QuerySet(value.clone()),
        );
    }

    fn retain_render_pipeline(&mut self, value: &RenderPipeline) {
        self.retain(
            acacia_rhi::ObjectHandle::RenderPipeline(value.raw()),
            CommandResource::RenderPipeline(value.clone()),
        );
    }

    fn retain_texture(&mut self, value: &Texture) {
        self.retain(
            acacia_rhi::ObjectHandle::Texture(value.raw()),
            CommandResource::Texture(value.clone()),
        );
    }

    fn retain_texture_view(&mut self, value: &TextureView) {
        self.handles
            .insert(acacia_rhi::ObjectHandle::Texture(value.texture_raw()));
        self.retain(
            acacia_rhi::ObjectHandle::TextureView(value.raw()),
            CommandResource::TextureView(value.clone()),
        );
    }

    pub(crate) fn references_texture(&self, texture: acacia_rhi::TextureHandle) -> bool {
        self.handles
            .contains(&acacia_rhi::ObjectHandle::Texture(texture))
    }
}

#[derive(Debug)]
pub struct CommandBuffer {
    packet: acacia_rhi::CommandPacket<'static>,
    resources: CommandResources,
}

impl CommandBuffer {
    pub(crate) fn into_parts(self) -> (acacia_rhi::CommandPacket<'static>, CommandResources) {
        (self.packet, self.resources)
    }
}

#[derive(Debug)]
pub struct CommandEncoder {
    packet: acacia_rhi::CommandPacket<'static>,
    resources: CommandResources,
}

impl CommandEncoder {
    pub(crate) fn new(descriptor: &CommandEncoderDescriptor<'_>) -> Self {
        Self {
            packet: acacia_rhi::CommandPacket {
                label: descriptor.label.map(str::to_string),
                operations: Vec::new(),
            },
            resources: CommandResources::default(),
        }
    }

    pub fn begin_render_pass<'a>(
        &'a mut self,
        descriptor: &RenderPassDescriptor<'_>,
    ) -> RenderPass<'a> {
        for attachment in descriptor.color_attachments.iter().flatten() {
            self.resources.retain_texture_view(attachment.view);
            if let Some(resolve_target) = attachment.resolve_target {
                self.resources.retain_texture_view(resolve_target);
            }
        }
        if let Some(attachment) = descriptor.depth_stencil_attachment {
            self.resources.retain_texture_view(attachment.view);
        }
        if let Some(writes) = descriptor.timestamp_writes {
            self.resources.retain_query_set(writes.query_set);
        }
        if let Some(query_set) = descriptor.occlusion_query_set {
            self.resources.retain_query_set(query_set);
        }
        let color_attachments = descriptor
            .color_attachments
            .iter()
            .map(|attachment| {
                attachment.map(|attachment| {
                    assert!(
                        attachment.depth_slice.is_none(),
                        "3D texture depth-slice attachments are not supported"
                    );
                    acacia_rhi::ColorAttachment {
                        view: attachment.view.raw(),
                        resolve_target: attachment.resolve_target.map(TextureView::raw),
                        ops: acacia_rhi::AttachmentOps {
                            load: attachment.ops.load,
                            store: attachment.ops.store,
                        },
                    }
                })
            })
            .collect();
        let depth_stencil_attachment = descriptor.depth_stencil_attachment.map(|attachment| {
            acacia_rhi::DepthStencilAttachment {
                view: attachment.view.raw(),
                depth_ops: attachment.depth_ops.map(|ops| acacia_rhi::AttachmentOps {
                    load: ops.load,
                    store: ops.store,
                }),
                stencil_ops: attachment.stencil_ops.map(|ops| acacia_rhi::AttachmentOps {
                    load: ops.load,
                    store: ops.store,
                }),
            }
        });
        RenderPass {
            encoder: self,
            packet: Some(acacia_rhi::RenderPassPacket {
                descriptor: acacia_rhi::RenderPassDescriptor {
                    label: descriptor.label.map(str::to_string),
                    color_attachments,
                    depth_stencil_attachment,
                    timestamp_writes: descriptor.timestamp_writes.map(|writes| {
                        acacia_rhi::TimestampWrites {
                            query_set: writes.query_set.raw(),
                            beginning_of_pass: writes.beginning_of_pass_write_index,
                            end_of_pass: writes.end_of_pass_write_index,
                        }
                    }),
                    occlusion_query_set: descriptor.occlusion_query_set.map(QuerySet::raw),
                    multiview_mask: descriptor.multiview_mask.map(NonZeroU32::get),
                },
                commands: Vec::new(),
            }),
        }
    }

    pub fn begin_compute_pass<'a>(
        &'a mut self,
        descriptor: &ComputePassDescriptor<'_>,
    ) -> ComputePass<'a> {
        if let Some(writes) = descriptor.timestamp_writes {
            self.resources.retain_query_set(writes.query_set);
        }
        ComputePass {
            encoder: self,
            packet: Some(acacia_rhi::ComputePassPacket {
                label: descriptor.label.map(str::to_string),
                timestamp_writes: descriptor.timestamp_writes.map(|writes| {
                    acacia_rhi::TimestampWrites {
                        query_set: writes.query_set.raw(),
                        beginning_of_pass: writes.beginning_of_pass_write_index,
                        end_of_pass: writes.end_of_pass_write_index,
                    }
                }),
                commands: Vec::new(),
            }),
        }
    }

    pub fn copy_buffer_to_buffer(
        &mut self,
        source: &Buffer,
        source_offset: u64,
        destination: &Buffer,
        destination_offset: u64,
        size: u64,
    ) {
        self.resources.retain_buffer(source);
        self.resources.retain_buffer(destination);
        self.transfer(acacia_rhi::TransferCommand::CopyBufferToBuffer {
            source: source.raw(),
            source_offset,
            destination: destination.raw(),
            destination_offset,
            size,
        });
    }

    pub fn write_buffer(&mut self, buffer: &Buffer, offset: u64, data: &[u8]) {
        self.write_buffer_owned(buffer, offset, data.to_vec());
    }

    pub(crate) fn write_buffer_owned(&mut self, buffer: &Buffer, offset: u64, data: Vec<u8>) {
        self.resources.retain_buffer(buffer);
        self.transfer(acacia_rhi::TransferCommand::WriteBuffer {
            buffer: buffer.raw(),
            offset,
            data: data.into(),
        });
    }

    pub fn write_texture(
        &mut self,
        destination: TexelCopyTextureInfo<'_>,
        data: &[u8],
        layout: TexelCopyBufferLayout,
        size: Extent3d,
    ) {
        self.resources.retain_texture(destination.texture);
        self.transfer(acacia_rhi::TransferCommand::WriteTexture {
            destination: destination.to_rhi(),
            layout: layout.to_rhi(),
            size,
            data: data.to_vec().into(),
        });
    }

    pub fn copy_buffer_to_texture(
        &mut self,
        source: TexelCopyBufferInfo<'_>,
        destination: TexelCopyTextureInfo<'_>,
        size: Extent3d,
    ) {
        self.resources.retain_buffer(source.buffer);
        self.resources.retain_texture(destination.texture);
        self.transfer(acacia_rhi::TransferCommand::CopyBufferToTexture {
            source: source.to_rhi(),
            destination: destination.to_rhi(),
            size,
        });
    }

    pub fn copy_texture_to_buffer(
        &mut self,
        source: TexelCopyTextureInfo<'_>,
        destination: TexelCopyBufferInfo<'_>,
        size: Extent3d,
    ) {
        self.resources.retain_texture(source.texture);
        self.resources.retain_buffer(destination.buffer);
        self.transfer(acacia_rhi::TransferCommand::CopyTextureToBuffer {
            source: source.to_rhi(),
            destination: destination.to_rhi(),
            size,
        });
    }

    pub fn copy_texture_to_texture(
        &mut self,
        source: TexelCopyTextureInfo<'_>,
        destination: TexelCopyTextureInfo<'_>,
        size: Extent3d,
    ) {
        self.resources.retain_texture(source.texture);
        self.resources.retain_texture(destination.texture);
        self.transfer(acacia_rhi::TransferCommand::CopyTextureToTexture {
            source: source.to_rhi(),
            destination: destination.to_rhi(),
            size,
        });
    }

    pub fn clear_buffer(&mut self, buffer: &Buffer, offset: u64, size: Option<u64>) {
        self.resources.retain_buffer(buffer);
        self.transfer(acacia_rhi::TransferCommand::ClearBuffer {
            buffer: buffer.raw(),
            offset,
            size,
        });
    }

    pub fn resolve_query_set(
        &mut self,
        query_set: &QuerySet,
        range: Range<u32>,
        destination: &Buffer,
        destination_offset: u64,
    ) {
        self.resources.retain_query_set(query_set);
        self.resources.retain_buffer(destination);
        self.transfer(acacia_rhi::TransferCommand::ResolveQuerySet {
            query_set: query_set.raw(),
            first_query: range.start,
            query_count: range.end.saturating_sub(range.start),
            destination: destination.raw(),
            destination_offset,
        });
    }

    pub fn write_timestamp(&mut self, query_set: &QuerySet, query_index: u32) {
        self.resources.retain_query_set(query_set);
        self.transfer(acacia_rhi::TransferCommand::WriteTimestamp {
            query_set: query_set.raw(),
            query_index,
        });
    }

    #[must_use]
    pub fn finish(self) -> CommandBuffer {
        CommandBuffer {
            packet: self.packet,
            resources: self.resources,
        }
    }

    fn transfer(&mut self, command: acacia_rhi::TransferCommand<'static>) {
        match self.packet.operations.last_mut() {
            Some(acacia_rhi::FrameOperation::Transfer(packet)) => packet.commands.push(command),
            _ => self
                .packet
                .operations
                .push(acacia_rhi::FrameOperation::Transfer(
                    acacia_rhi::TransferPacket {
                        label: None,
                        commands: vec![command],
                    },
                )),
        }
    }
}
