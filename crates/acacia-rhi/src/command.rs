use std::borrow::Cow;

use crate::{
    BindGroupHandle, BufferHandle, Color, ComputePipelineHandle, IndexFormat, Origin3d, QuerySetHandle,
    RenderPipelineHandle, TextureAspect, TextureHandle, TextureViewHandle,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BufferSlice {
    pub buffer: BufferHandle,
    pub offset: u64,
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextureCopyView {
    pub texture: TextureHandle,
    pub mip_level: u32,
    pub origin: Origin3d,
    pub aspect: TextureAspect,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct BufferDataLayout {
    pub offset: u64,
    pub bytes_per_row: Option<u32>,
    pub rows_per_image: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BufferTextureCopyView {
    pub buffer: BufferHandle,
    pub layout: BufferDataLayout,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LoadOp<T> {
    Load,
    Clear(T),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StoreOp {
    Store,
    Discard,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AttachmentOps<T> {
    pub load: LoadOp<T>,
    pub store: StoreOp,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColorAttachment {
    pub view: TextureViewHandle,
    pub resolve_target: Option<TextureViewHandle>,
    pub ops: AttachmentOps<Color>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DepthStencilAttachment {
    pub view: TextureViewHandle,
    pub depth_ops: Option<AttachmentOps<f32>>,
    pub stencil_ops: Option<AttachmentOps<u32>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimestampWrites {
    pub query_set: QuerySetHandle,
    pub beginning_of_pass: Option<u32>,
    pub end_of_pass: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RenderPassDescriptor {
    pub label: Option<String>,
    pub color_attachments: Vec<Option<ColorAttachment>>,
    pub depth_stencil_attachment: Option<DepthStencilAttachment>,
    pub timestamp_writes: Option<TimestampWrites>,
    pub occlusion_query_set: Option<QuerySetHandle>,
    pub multiview_mask: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum RenderCommand {
    SetPipeline(RenderPipelineHandle),
    SetBindGroup {
        index: u32,
        bind_group: BindGroupHandle,
        dynamic_offsets: Vec<u32>,
    },
    SetVertexBuffer {
        slot: u32,
        slice: BufferSlice,
    },
    SetIndexBuffer {
        slice: BufferSlice,
        format: IndexFormat,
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
    SetBlendConstant(Color),
    SetStencilReference(u32),
    SetImmediateData {
        offset: u32,
        data: Vec<u8>,
    },
    BeginOcclusionQuery(u32),
    EndOcclusionQuery,
    Draw {
        vertices: std::ops::Range<u32>,
        instances: std::ops::Range<u32>,
    },
    DrawIndexed {
        indices: std::ops::Range<u32>,
        base_vertex: i32,
        instances: std::ops::Range<u32>,
    },
    DrawIndirect {
        buffer: BufferHandle,
        offset: u64,
    },
    DrawIndexedIndirect {
        buffer: BufferHandle,
        offset: u64,
    },
    MultiDrawIndirect {
        buffer: BufferHandle,
        offset: u64,
        count: u32,
    },
    MultiDrawIndexedIndirect {
        buffer: BufferHandle,
        offset: u64,
        count: u32,
    },
    MultiDrawIndirectCount {
        buffer: BufferHandle,
        offset: u64,
        count_buffer: BufferHandle,
        count_buffer_offset: u64,
        max_count: u32,
    },
    MultiDrawIndexedIndirectCount {
        buffer: BufferHandle,
        offset: u64,
        count_buffer: BufferHandle,
        count_buffer_offset: u64,
        max_count: u32,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct RenderPassPacket {
    pub descriptor: RenderPassDescriptor,
    pub commands: Vec<RenderCommand>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ComputeCommand {
    SetPipeline(ComputePipelineHandle),
    SetBindGroup {
        index: u32,
        bind_group: BindGroupHandle,
        dynamic_offsets: Vec<u32>,
    },
    SetImmediateData {
        offset: u32,
        data: Vec<u8>,
    },
    DispatchWorkgroups([u32; 3]),
    DispatchWorkgroupsIndirect {
        buffer: BufferHandle,
        offset: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComputePassPacket {
    pub label: Option<String>,
    pub timestamp_writes: Option<TimestampWrites>,
    pub commands: Vec<ComputeCommand>,
}

/// A transfer a submission makes. The bytes a write uploads are borrowed for
/// as long as the submission is, and the backend copies them into staging
/// while it records the write, so a submission can upload bytes it does not
/// own without copying them first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferCommand<'a> {
    WriteBuffer {
        buffer: BufferHandle,
        offset: u64,
        data: Cow<'a, [u8]>,
    },
    WriteTexture {
        destination: TextureCopyView,
        layout: BufferDataLayout,
        size: crate::Extent3d,
        data: Cow<'a, [u8]>,
    },
    CopyBufferToBuffer {
        source: BufferHandle,
        source_offset: u64,
        destination: BufferHandle,
        destination_offset: u64,
        size: u64,
    },
    CopyBufferToTexture {
        source: BufferTextureCopyView,
        destination: TextureCopyView,
        size: crate::Extent3d,
    },
    CopyTextureToBuffer {
        source: TextureCopyView,
        destination: BufferTextureCopyView,
        size: crate::Extent3d,
    },
    CopyTextureToTexture {
        source: TextureCopyView,
        destination: TextureCopyView,
        size: crate::Extent3d,
    },
    ClearBuffer {
        buffer: BufferHandle,
        offset: u64,
        size: Option<u64>,
    },
    ResolveQuerySet {
        query_set: QuerySetHandle,
        first_query: u32,
        query_count: u32,
        destination: BufferHandle,
        destination_offset: u64,
    },
    WriteTimestamp {
        query_set: QuerySetHandle,
        query_index: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferPacket<'a> {
    pub label: Option<String>,
    pub commands: Vec<TransferCommand<'a>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum FrameOperation<'a> {
    Transfer(TransferPacket<'a>),
    Compute(ComputePassPacket),
    Render(RenderPassPacket),
}

/// Backend-neutral commands recorded by one Acacia command encoder.
///
/// Packet boundaries are retained through submission so a backend may encode
/// independent packets concurrently without changing their queue order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CommandPacket<'a> {
    pub label: Option<String>,
    pub operations: Vec<FrameOperation<'a>>,
}

/// One queue submission containing command packets in deterministic order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OrderedSubmission<'a> {
    pub label: Option<String>,
    pub packets: Vec<CommandPacket<'a>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum QueryType {
    Occlusion,
    Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct QuerySetDescriptor {
    pub label: Option<String>,
    pub ty: QueryType,
    pub count: u32,
}

impl QuerySetDescriptor {
    /// Creates an unlabeled query set descriptor.
    #[must_use]
    pub const fn new(ty: QueryType, count: u32) -> Self {
        Self { label: None, ty, count }
    }

    /// Sets the debug label on this query set descriptor.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
}
