use thiserror::Error;

use crate::{
    BackendId, Extent3d, IndexFormat, ObjectKind, Origin3d, QueryType, TextureAspect, TextureCopySide, TextureFormat,
    TextureFormatFeatures, TextureHandle, TextureSubresourceRange, TextureUsages,
};

pub type RhiResult<T> = Result<T, RhiError>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceIssue {
    Outdated,
    Lost,
    Timeout,
    OutOfMemory,
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum CommandValidationError {
    #[error("{kind:?} handle is not live")]
    HandleNotLive { kind: ObjectKind },
    #[error("{name} ({value}) is not aligned to {alignment}")]
    UnalignedValue {
        name: &'static str,
        value: u64,
        alignment: u64,
    },
    #[error("command requires {feature}")]
    MissingFeature { feature: &'static str },
    #[error("{name} range ({offset}..+{length}) is empty or exceeds buffer size {buffer_size}")]
    BufferRangeOutOfBounds {
        name: &'static str,
        offset: u64,
        length: u64,
        buffer_size: u64,
    },
    #[error("buffer slice range ({offset}..+{size}) is empty, overflowing, or exceeds buffer size {buffer_size}")]
    BufferSliceOutOfBounds { offset: u64, size: u64, buffer_size: u64 },
    #[error("indirect buffer range ({offset}..+{size}) is empty, overflowing, or exceeds buffer size {buffer_size}")]
    IndirectBufferRangeOutOfBounds { offset: u64, size: u64, buffer_size: u64 },
    #[error("submission references a buffer with an active readback")]
    BufferHasActiveReadback,
    #[error("draw, dispatch, or immediate data command has no active pipeline")]
    NoActivePipeline,
    #[error("immediate data offset {offset} or length {length} is not aligned to {alignment}")]
    ImmediateDataUnaligned { offset: u32, length: usize, alignment: u32 },
    #[error("immediate data range ({offset}..+{length}) exceeds device limit {max_size}")]
    ImmediateDataExceedsDeviceLimit { offset: u32, length: usize, max_size: u32 },
    #[error("immediate data range ({offset}..+{length}) is empty or outside pipeline layout size {pipeline_size}")]
    ImmediateDataOutOfPipelineRange {
        offset: u32,
        length: u32,
        pipeline_size: u32,
    },
    #[error("bind group index {index} exceeds device limit {max_bind_groups}")]
    BindGroupIndexOutOfBounds { index: u32, max_bind_groups: u32 },
    #[error("bind group {index} is not set")]
    MissingBindGroup { index: u32 },
    #[error("bind group {index} was created from a different layout")]
    BindGroupLayoutMismatch { index: u32 },
    #[error("required shader bind group {group} is not set")]
    MissingShaderBindGroup { group: u32 },
    #[error("required shader buffer binding {group}:{binding} is absent")]
    MissingShaderBufferBinding { group: u32, binding: u32 },
    #[error("buffer binding {group}:{binding} size {actual_size} is smaller than required {required_size}")]
    BufferBindingTooSmall {
        group: u32,
        binding: u32,
        actual_size: u64,
        required_size: u64,
    },
    #[error("bind group dynamic offset count {actual} does not match expected {expected}")]
    DynamicOffsetCountMismatch { expected: usize, actual: usize },
    #[error("dynamic offset {offset} for binding {binding} is not aligned to {alignment}")]
    DynamicOffsetUnaligned { binding: u32, offset: u64, alignment: u64 },
    #[error(
        "dynamic offset for binding {binding} ({base_offset}+{dynamic_offset}+{binding_size}) exceeds {buffer_size}"
    )]
    DynamicOffsetOutOfBounds {
        binding: u32,
        base_offset: u64,
        dynamic_offset: u64,
        binding_size: u64,
        buffer_size: u64,
    },
    #[error("dynamic buffer binding {binding} offset ({base_offset} + {dynamic_offset}) overflows")]
    DynamicBufferOffsetOverflow {
        binding: u32,
        base_offset: u64,
        dynamic_offset: u64,
    },
    #[error("dispatch workgroup dimensions {workgroups:?} are zero or exceed limit {max_per_dimension}")]
    InvalidDispatchDimensions {
        workgroups: [u32; 3],
        max_per_dimension: u32,
    },
    #[error("timestamp writes contain no query index")]
    EmptyTimestampWrites,
    #[error("timestamp query requires QueryType::Timestamp, got {actual:?}")]
    InvalidTimestampQuerySetType { actual: QueryType },
    #[error("timestamp query index {index} is out of bounds for query set count {count}")]
    TimestampQueryOutOfBounds { index: u32, count: u32 },
    #[error("beginning and end pass timestamps must use different queries (both use {index})")]
    DuplicatePassTimestampQuery { index: u32 },
    #[error("render pass occlusion query set requires QueryType::Occlusion, got {actual:?}")]
    InvalidOcclusionQuerySetType { actual: QueryType },
    #[error("begin occlusion query requires an occlusion query set on the render pass")]
    MissingOcclusionQuerySet,
    #[error("an occlusion query is already active in this render pass")]
    OcclusionQueryAlreadyActive,
    #[error("occlusion query index {index} is out of bounds for query set count {count}")]
    OcclusionQueryOutOfBounds { index: u32, count: u32 },
    #[error("no occlusion query is active")]
    NoActiveOcclusionQuery,
    #[error("occlusion query was not ended before pass end")]
    UnclosedOcclusionQuery,
    #[error("query resolve range {first_query}..+{query_count} is empty or exceeds query set count {available}")]
    QueryRangeOutOfBounds {
        first_query: u32,
        query_count: u32,
        available: u32,
    },
    #[error("render pipeline color target formats {pipeline:?} do not match pass attachments {pass:?}")]
    RenderPipelineColorFormatsMismatch {
        pipeline: Box<[Option<TextureFormat>]>,
        pass: Box<[Option<TextureFormat>]>,
    },
    #[error("render pipeline depth/stencil format {pipeline:?} does not match pass attachment {pass:?}")]
    RenderPipelineDepthStencilMismatch {
        pipeline: Option<TextureFormat>,
        pass: Option<TextureFormat>,
    },
    #[error("render pipeline sample count {pipeline} does not match pass sample count {pass}")]
    RenderPipelineSampleCountMismatch { pipeline: u32, pass: u32 },
    #[error("render pipeline multiview mask {pipeline:?} does not match pass multiview mask {pass:?}")]
    RenderPipelineMultiviewMaskMismatch { pipeline: Option<u32>, pass: Option<u32> },
    #[error("vertex buffer slot {slot} exceeds device limit {max_vertex_buffers}")]
    VertexBufferSlotOutOfBounds { slot: u32, max_vertex_buffers: u32 },
    #[error("vertex buffer slot {slot} is not bound")]
    UnboundVertexBufferSlot { slot: u32 },
    #[error("index buffer range ({offset}, size {size}) is not aligned to {format:?} ({alignment} bytes)")]
    IndexBufferUnaligned {
        format: IndexFormat,
        offset: u64,
        size: u64,
        alignment: u64,
    },
    #[error("viewport has non-finite values, negative extent, or invalid depth range")]
    InvalidViewport,
    #[error("viewport exceeds maximum dimension {max_dimension}")]
    ViewportOutOfBounds { max_dimension: u32 },
    #[error("scissor rect ({x}, {y}, {width}x{height}) exceeds attachment ({attachment_width}x{attachment_height})")]
    ScissorRectOutOfBounds {
        x: u32,
        y: u32,
        width: u32,
        height: u32,
        attachment_width: u32,
        attachment_height: u32,
    },
    #[error("blend constant components must be finite")]
    NonFiniteBlendConstant,
    #[error("draw range {start}..{end} is reversed")]
    ReversedDrawRange { start: u32, end: u32 },
    #[error("indexed draw has no index buffer")]
    MissingIndexBuffer,
    #[error("index format {actual:?} does not match strip pipeline format {expected:?}")]
    StripIndexFormatMismatch { expected: IndexFormat, actual: IndexFormat },
    #[error("index offset for start {start} ({format:?}) overflows")]
    IndexOffsetOverflow { start: u32, format: IndexFormat },
    #[error("index byte count for {count} indices ({format:?}) overflows")]
    IndexCountOverflow { count: u32, format: IndexFormat },
    #[error("index range {start}..{end} ({format:?}) exceeds bound slice size {bound_size}")]
    IndexRangeOutOfBounds {
        start: u32,
        end: u32,
        format: IndexFormat,
        bound_size: u64,
    },
    #[error("multi-draw count must be nonzero")]
    ZeroMultiDrawCount,
    #[error("multi-draw indirect range for count {count} with stride {stride} overflows")]
    MultiDrawIndirectRangeOverflow { count: u32, stride: u64 },
    #[error(
        "source ({source_offset}) and destination ({destination_offset}) buffer copy ranges of size {size} overlap"
    )]
    OverlappingBufferCopy {
        source_offset: u64,
        destination_offset: u64,
        size: u64,
    },
    #[error("texture copy extent {size:?} is empty")]
    EmptyTextureCopyExtent { size: Extent3d },
    #[error("texture copy mip level {mip_level} is out of bounds for mip count {mip_level_count}")]
    TextureCopyMipLevelOutOfBounds { mip_level: u32, mip_level_count: u32 },
    #[error("texture copy aspect {aspect:?} is invalid for format {format:?}")]
    InvalidTextureCopyAspect {
        format: TextureFormat,
        aspect: TextureAspect,
    },
    #[error("depth/stencil or multisampled ({format:?}, {sample_count}x) copy must cover full mip {mip_extent:?}")]
    PartialDepthStencilOrMultisampledCopy {
        format: TextureFormat,
        sample_count: u32,
        origin: Origin3d,
        size: Extent3d,
        mip_extent: Extent3d,
    },
    #[error("texture copy region origin {origin:?} size {size:?} exceeds mip extent {mip_extent:?}")]
    TextureCopyExtentOutOfBounds {
        origin: Origin3d,
        size: Extent3d,
        mip_extent: Extent3d,
    },
    #[error("texture copy region is not aligned to {format:?} block size {block_width}x{block_height}")]
    TextureCopyNotBlockAligned {
        format: TextureFormat,
        block_width: u32,
        block_height: u32,
    },
    #[error("texture format {format:?} aspect {aspect:?} is forbidden for buffer-texture copy {side:?}")]
    UnsupportedBufferTextureCopyDirection {
        format: TextureFormat,
        aspect: TextureAspect,
        side: TextureCopySide,
    },
    #[error("buffer-texture copies require a single-sampled texture, got {sample_count}x")]
    MultisampledBufferTextureCopy { sample_count: u32 },
    #[error("texture format {format:?} aspect {aspect:?} is not copyable")]
    UncopyableTextureFormatAspect {
        format: TextureFormat,
        aspect: TextureAspect,
    },
    #[error("texel buffer offset {offset} is not aligned to {alignment}")]
    TexelBufferOffsetUnaligned { offset: u64, alignment: u32 },
    #[error("bytes_per_row {bytes_per_row} is not a multiple of block size {block_size}")]
    BytesPerRowNotBlockMultiple { bytes_per_row: u32, block_size: u32 },
    #[error("encoder texel copy bytes_per_row {bytes_per_row} is not aligned to {alignment}")]
    BytesPerRowUnaligned { bytes_per_row: u32, alignment: u32 },
    #[error("texel row size ({row_blocks} blocks * {block_size} bytes) overflows")]
    TexelRowSizeOverflow { row_blocks: u32, block_size: u32 },
    #[error("bytes_per_row {bytes_per_row} is smaller than minimum row size {minimum}")]
    BytesPerRowTooSmall { bytes_per_row: u32, minimum: u32 },
    #[error("multi-row texel copies require bytes_per_row")]
    MissingBytesPerRow,
    #[error("rows_per_image {rows_per_image} is smaller than copy height {minimum}")]
    RowsPerImageTooSmall { rows_per_image: u32, minimum: u32 },
    #[error("multi-image texel copies require rows_per_image")]
    MissingRowsPerImage,
    #[error("texel image layout overflows")]
    TexelImageLayoutOverflow,
    #[error("texel row layout overflows")]
    TexelRowLayoutOverflow,
    #[error("texel copy byte range overflows")]
    TexelCopyByteRangeOverflow,
    #[error("texel copy requires {required_bytes} bytes but only {available_bytes} are available")]
    TexelCopyBufferTooShort { required_bytes: u64, available_bytes: u64 },
    #[error("texture-to-texture copy formats {source_format:?} and {destination_format:?} are not copy-compatible")]
    IncompatibleTextureCopyFormats {
        source_format: TextureFormat,
        destination_format: TextureFormat,
    },
    #[error("texture-to-texture copy sample counts {source_samples} and {destination_samples} do not match")]
    TextureCopySampleCountMismatch {
        source_samples: u32,
        destination_samples: u32,
    },
    #[error("multi-planar texture format {format:?} must be copied one plane at a time through a buffer")]
    MultiPlanarTextureToTextureCopy { format: TextureFormat },
    #[error("texture-to-texture copy of format {format:?} must include every aspect, got {aspect:?}")]
    PartialAspectTextureToTextureCopy {
        format: TextureFormat,
        aspect: TextureAspect,
    },
    #[error("source and destination texture subresources overlap at mip level {mip_level}")]
    OverlappingTextureCopy { mip_level: u32 },
    #[error("texture access selects aspect {aspect:?} absent from the native image")]
    TextureAccessAspectAbsent { aspect: TextureAspect },
    #[error("texture subresource range {range:?} overflows")]
    SubresourceRangeOverflow { range: TextureSubresourceRange },
    #[error(
        "texture {texture:?} mip {mip_level} layer {array_layer} requires conflicting layouts at one command position"
    )]
    ConflictingSubresourceLayouts {
        texture: TextureHandle,
        mip_level: u32,
        array_layer: u32,
    },
    #[error("cannot synchronize {kind:?} {handle_bits:#018x} between render commands {previous_command} and {command}")]
    InPassSynchronizationHazard {
        kind: ObjectKind,
        handle_bits: u64,
        previous_command: usize,
        command: usize,
    },
}

fn format_invalid_command(
    operation: usize,
    command: Option<usize>,
    pass: Option<&str>,
    reason: &CommandValidationError,
) -> String {
    match pass {
        Some(label) => {
            format!("invalid submission operation {operation}, command {command:?}: render pass `{label}`: {reason}")
        }
        None => format!("invalid submission operation {operation}, command {command:?}: {reason}"),
    }
}

#[derive(Debug, Error)]
pub enum RhiError {
    #[error("backend {backend:?} has no adapter at index {adapter_index}")]
    AdapterNotFound { backend: BackendId, adapter_index: u32 },
    #[error("backend {backend:?} rejected the device request: {reason}")]
    DeviceRequestRejected { backend: BackendId, reason: String },
    #[error("required graphics feature is unavailable: {feature}")]
    RequiredFeatureMissing { feature: &'static str },
    #[error("required graphics limit {name}={required} is not satisfied by supported value {supported}")]
    LimitExceeded {
        name: &'static str,
        required: u64,
        supported: u64,
    },
    #[error(
        "required texture format {format:?} is unsupported: required usages {required_usages:?}, supported usages {supported_usages:?}, required features {required_features:?}, supported features {supported_features:?}"
    )]
    RequiredFormatUnsupported {
        format: TextureFormat,
        required_usages: TextureUsages,
        supported_usages: TextureUsages,
        required_features: TextureFormatFeatures,
        supported_features: TextureFormatFeatures,
    },
    #[error("invalid {kind:?} handle {bits:#018x}")]
    InvalidHandle { kind: ObjectKind, bits: u64 },
    #[error("invalid descriptor for {object}: {reason}")]
    InvalidDescriptor { object: &'static str, reason: String },
    #[error("{}", format_invalid_command(*operation, *command, pass.as_deref(), reason))]
    InvalidCommand {
        operation: usize,
        command: Option<usize>,
        pass: Option<String>,
        #[source]
        reason: CommandValidationError,
    },
    #[error("resource usage is incompatible with the requested operation: {reason}")]
    UsageMismatch { reason: String },
    #[error("surface operation failed: {0:?}")]
    Surface(SurfaceIssue),
    #[error("graphics device was lost: {reason}")]
    DeviceLost { reason: String },
    #[error("shader artifact was rejected: {0}")]
    ShaderRejected(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[error("graphics operation is unsupported: {operation}")]
    Unsupported { operation: &'static str },
    #[error("graphics resource allocation failed: {reason}")]
    ResourceExhausted { reason: String },
    #[error("backend {backend:?} failed with code {code}: {message}")]
    Backend {
        backend: BackendId,
        code: String,
        message: String,
    },
}
