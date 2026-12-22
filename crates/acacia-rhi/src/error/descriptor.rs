#[cfg(test)]
#[path = "../tests/error/descriptor_display/mod.rs"]
mod display_tests;

use thiserror::Error;

use crate::{
    BufferUsages, CompositeAlphaMode, Extent3d, MemoryIntent, PipelineConstantType, PresentMode, PrimitiveTopology,
    QueryType, ShaderBindingArray, ShaderEntryPointId, ShaderStage, ShaderStages, StorageTextureAccess, SubmissionId,
    TextureAspect, TextureDimension, TextureFormat, TextureUsages, TextureViewDimension, VertexFormat,
};

#[derive(Debug, Clone, PartialEq, Error)]
pub enum DescriptorValidationError {
    // Buffer & memory allocation
    #[error("buffer size must be nonzero")]
    ZeroBufferSize,
    #[error("buffer usage must be nonzero")]
    EmptyBufferUsage,
    #[error("transient attachment memory is only valid for textures")]
    TransientMemoryOnBuffer,
    #[error("MAP_READ may only be combined with COPY_DST, got {usage:?}")]
    MapReadInvalidUsageCombination { usage: BufferUsages },
    #[error("MAP_READ requires CpuReadback memory intent, got {memory:?}")]
    MapReadRequiresCpuReadback { memory: MemoryIntent },
    #[error("staging buffer size must be nonzero")]
    ZeroStagingBufferSize,
    #[error("buffer write was recorded without reserved staging")]
    StagingNotReserved,
    #[error("buffer write at offset {offset} of length {length} exceeds buffer size {buffer_size}")]
    BufferWriteOutOfBounds {
        offset: u64,
        length: usize,
        buffer_size: u64,
    },
    #[error("cannot map memory that is not host-visible")]
    AllocationNotHostVisible,
    #[error("mapped range {offset}..+{length} exceeds allocation size {allocation_size}")]
    MappedAllocationRangeOutOfBounds {
        offset: usize,
        length: usize,
        allocation_size: u64,
    },

    // Texture & texture view
    #[error("texture extent {size:?} must be nonzero")]
    ZeroTextureExtent { size: Extent3d },
    #[error("texture mip level count must be nonzero")]
    ZeroTextureMipLevelCount,
    #[error("texture sample count must be nonzero")]
    ZeroTextureSampleCount,
    #[error("texture usage must be nonzero")]
    EmptyTextureUsage,
    #[error("extent {size:?} is invalid for {dimension:?} texture")]
    InvalidTextureExtentForDimension {
        dimension: TextureDimension,
        size: Extent3d,
    },
    #[error("mip level count {mip_level_count} exceeds maximum {maximum}")]
    TextureMipLevelCountExceedsMaximum { mip_level_count: u32, maximum: u32 },
    #[error("multisampled texture ({sample_count} samples) cannot have {mip_level_count} mip levels")]
    MultisampledTextureMultipleMips { sample_count: u32, mip_level_count: u32 },
    #[error(
        "multisampled texture ({sample_count} samples, {dimension:?}, {layers} layers, {usage:?}) \
         must be single-layer 2D render attachment without copy or storage usage"
    )]
    InvalidMultisampledTexture {
        sample_count: u32,
        dimension: TextureDimension,
        layers: u32,
        usage: TextureUsages,
    },
    #[error("texture format {format:?} is unavailable")]
    FormatUnavailable { format: TextureFormat },
    #[error("sample count {sample_count} is unsupported")]
    UnsupportedSampleCount { sample_count: u32 },
    #[error("format {format:?} does not support sample count {sample_count}")]
    FormatUnsupportedSampleCount { format: TextureFormat, sample_count: u32 },
    #[error("texture extent {width}x{height} for {format:?} is not aligned to {block_width}x{block_height} blocks")]
    TextureExtentNotBlockAligned {
        format: TextureFormat,
        width: u32,
        height: u32,
        block_width: u32,
        block_height: u32,
    },
    #[error("compressed 3D texture format {format:?} is unsupported")]
    Compressed3dTextureUnsupported { format: TextureFormat },
    #[error(
        "multi-planar texture {format:?} ({dimension:?}, {size:?}, {mip_level_count} mips, \
         {sample_count} samples) must be even-sized 2D of one layer, mip and sample without view formats"
    )]
    InvalidMultiPlanarTexture {
        format: TextureFormat,
        dimension: TextureDimension,
        size: Extent3d,
        mip_level_count: u32,
        sample_count: u32,
    },
    #[error("view format {format:?} is duplicated")]
    DuplicateViewFormat { format: TextureFormat },
    #[error("view format {view_format:?} is not compatible with {texture_format:?}")]
    IncompatibleViewFormat {
        texture_format: TextureFormat,
        view_format: TextureFormat,
    },
    #[error("transient attachments may only use RENDER_ATTACHMENT, got {usage:?}")]
    TransientAttachmentInvalidUsage { usage: TextureUsages },
    #[error("texture extent {extent:?} exceeds format limit {max_extent:?}")]
    TextureExtentExceedsFormatLimit { extent: Extent3d, max_extent: Extent3d },
    #[error("texture array layers {layers} exceed format limit {maximum}")]
    TextureLayersExceedFormatLimit { layers: u32, maximum: u32 },
    #[error("format {format:?} reports a zero resource-size limit")]
    ZeroFormatResourceSizeLimit { format: TextureFormat },
    #[error("texture resource size {size} exceeds limit {maximum}")]
    TextureResourceSizeExceedsLimit { size: u64, maximum: u64 },
    #[error("texture ({extent:?}, {layers} layers, {sample_count} samples) exceeds framebuffer limits")]
    TextureExceedsFramebufferLimits {
        extent: Extent3d,
        layers: u32,
        sample_count: u32,
    },
    #[error("format {format:?} aspect {aspect:?} has no copy footprint")]
    TextureFormatMissingCopyFootprint {
        format: TextureFormat,
        aspect: TextureAspect,
    },
    #[error("texture resource size calculation overflowed for {format:?}")]
    TextureResourceSizeOverflow { format: TextureFormat },
    #[error("texture view mip range {base_mip_level}..+{mip_level_count} exceeds {texture_mip_level_count} mips")]
    TextureViewMipRangeOutOfBounds {
        base_mip_level: u32,
        mip_level_count: u32,
        texture_mip_level_count: u32,
    },
    #[error("texture view layer range {base_array_layer}..+{array_layer_count} exceeds {texture_layers} layers")]
    TextureViewLayerRangeOutOfBounds {
        base_array_layer: u32,
        array_layer_count: u32,
        texture_layers: u32,
    },
    #[error("multi-planar texture {format:?} must be viewed through a plane aspect, got {aspect:?}")]
    MultiPlanarViewRequiresPlaneAspect {
        format: TextureFormat,
        aspect: TextureAspect,
    },
    #[error("multi-planar aspect {aspect:?} requires format {expected:?}, got {actual:?}")]
    MultiPlanarViewFormatMismatch {
        aspect: TextureAspect,
        expected: TextureFormat,
        actual: TextureFormat,
    },
    #[error("view format {view_format:?} is not declared by texture format {texture_format:?}")]
    TextureViewFormatNotDeclared {
        texture_format: TextureFormat,
        view_format: TextureFormat,
    },
    #[error("aspect {aspect:?} is invalid for format {format:?}")]
    InvalidAspectForFormat {
        format: TextureFormat,
        aspect: TextureAspect,
    },
    #[error(
        "view dimension {view_dimension:?} (layers {base_array_layer}..+{array_layer_count}) \
         is incompatible with {texture_dimension:?} texture"
    )]
    IncompatibleTextureViewDimension {
        texture_dimension: TextureDimension,
        view_dimension: TextureViewDimension,
        base_array_layer: u32,
        array_layer_count: u32,
    },
    #[error("backend rejected texture view for format {format:?} and dimension {dimension:?}")]
    NativeTextureViewCreationRejected {
        format: TextureFormat,
        dimension: TextureViewDimension,
    },

    // Sampler & query set
    #[error("sampler LOD range {lod_min_clamp}..={lod_max_clamp} is invalid")]
    InvalidSamplerLodRange { lod_min_clamp: f32, lod_max_clamp: f32 },
    #[error("sampler max_anisotropy must be nonzero")]
    ZeroSamplerAnisotropy,
    #[error("max_anisotropy {requested} exceeds device limit {limit}")]
    SamplerAnisotropyExceedsLimit { requested: u16, limit: f32 },
    #[error("anisotropic sampling ({max_anisotropy}x) requires every filter to be linear")]
    AnisotropicSamplerRequiresLinearFiltering { max_anisotropy: u16 },
    #[error("sampler clamp-to-border ({uses_border_address_mode}) disagrees with border color ({has_border_color})")]
    SamplerBorderColorMismatch {
        uses_border_address_mode: bool,
        has_border_color: bool,
    },
    #[error("query count must be nonzero")]
    ZeroQueryCount,
    #[error("query count {count} exceeds limit {limit}")]
    QueryCountExceedsLimit { count: u32, limit: u32 },
    #[error("query storage size overflowed for count {count}")]
    QueryStorageSizeOverflow { count: u32 },

    // Bind group layout & bind group
    #[error("binding number {binding} is duplicated")]
    DuplicateBindingNumber { binding: u32 },
    #[error("binding {binding} visibility must not be empty")]
    EmptyBindingVisibility { binding: u32 },
    #[error("binding {binding} has unknown visibility bits {bits:#x}")]
    UnknownBindingVisibilityBits { binding: u32, bits: u8 },
    #[error("layout cannot mix binding arrays with dynamic buffer offsets")]
    BindingArrayMixedWithDynamicBuffer,
    #[error("binding {binding} array count is zero")]
    ZeroBindingArrayCount { binding: u32 },
    #[error("binding array {binding} cannot use dynamic buffer offsets")]
    BindingArrayWithDynamicOffset { binding: u32 },
    #[error("binding {binding} minimum buffer binding size is zero")]
    ZeroMinBindingSize { binding: u32 },
    #[error("binding {binding} storage texture format {format:?} does not support {access:?}")]
    StorageTextureUnsupportedAccess {
        binding: u32,
        format: TextureFormat,
        access: StorageTextureAccess,
    },
    #[error("bind group has {actual} entries, layout expects {expected}")]
    BindGroupEntryCountMismatch { actual: usize, expected: usize },
    #[error("bind group entry {binding} is absent from its layout")]
    BindGroupEntryAbsentFromLayout { binding: u32 },
    #[error("binding {binding} resource kind differs from its layout")]
    BindGroupResourceKindMismatch { binding: u32 },
    #[error("binding {binding} array shape {actual_count:?} differs from layout {expected_count:?}")]
    BindGroupArrayShapeMismatch {
        binding: u32,
        expected_count: Option<u32>,
        actual_count: Option<usize>,
    },
    #[error("buffer binding {binding} offset {offset} is not aligned to {alignment}")]
    BufferBindingOffsetMisaligned { binding: u32, offset: u64, alignment: u64 },
    #[error("buffer binding {binding} size is zero")]
    ZeroBufferBindingSize { binding: u32 },
    #[error("buffer binding {binding} range {offset}..+{size} overflows")]
    BufferBindingRangeOverflow { binding: u32, offset: u64, size: u64 },
    #[error("buffer binding {binding} range {offset}..+{size} exceeds buffer size {buffer_size}")]
    BufferBindingRangeOutOfBounds {
        binding: u32,
        offset: u64,
        size: u64,
        buffer_size: u64,
    },
    #[error("buffer binding {binding} size {size} is smaller than layout minimum {minimum}")]
    BufferBindingBelowMinimumSize { binding: u32, size: u64, minimum: u64 },
    #[error("storage buffer binding {binding} size {size} is not aligned to {alignment}")]
    StorageBufferBindingSizeMisaligned { binding: u32, size: u64, alignment: u64 },
    #[error("comparison binding {binding} requires a comparison sampler")]
    ComparisonBindingRequiresComparisonSampler { binding: u32 },
    #[error("non-comparison binding {binding} cannot use a comparison sampler")]
    NonComparisonBindingWithComparisonSampler { binding: u32 },
    #[error("non-filtering binding {binding} requires nearest filtering without anisotropy")]
    NonFilteringBindingRequiresNearestSampler { binding: u32 },
    #[error(
        "binding {binding} texture view ({view_format:?}, {view_dimension:?}, {sample_count} samples) \
         does not match sampled-texture layout"
    )]
    SampledTextureBindingMismatch {
        binding: u32,
        view_format: TextureFormat,
        view_dimension: TextureViewDimension,
        sample_count: u32,
    },
    #[error("binding {binding} texture lacks STORAGE_BINDING usage (has {usage:?})")]
    StorageTextureBindingLacksUsage { binding: u32, usage: TextureUsages },
    #[error(
        "binding {binding} storage texture view ({actual_format:?}, {actual_dimension:?}, \
         {mip_level_count} mips, {sample_count} samples) disagrees with \
         ({expected_format:?}, {expected_dimension:?})"
    )]
    StorageTextureBindingMismatch {
        binding: u32,
        expected_format: TextureFormat,
        actual_format: TextureFormat,
        expected_dimension: TextureViewDimension,
        actual_dimension: TextureViewDimension,
        mip_level_count: u32,
        sample_count: u32,
    },
    #[error("dynamic buffer binding {binding} must be singular")]
    DynamicBufferBindingMustBeSingular { binding: u32 },
    #[error("{kind} binding array was not prepared")]
    UnpreparedBindingArray { kind: &'static str },
    #[error("descriptor pool size overflows u32")]
    DescriptorPoolSizeOverflow,
    #[error("binding {binding} resource array is unsupported by backend")]
    ResourceArrayUnsupportedByBackend { binding: u32 },
    #[error("sized binding {group}:{binding} buffer size {size} exceeds u32 ABI range")]
    SizedBindingExceedsU32 { group: u32, binding: u32, size: u64 },

    // Render & compute pipelines & shader interface
    #[error("vertex buffer stride must be nonzero")]
    ZeroVertexBufferStride,
    #[error("vertex buffer stride {stride} is not aligned to {alignment}")]
    VertexBufferStrideMisaligned { stride: u64, alignment: u64 },
    #[error("vertex buffer stride {stride} exceeds backend limit {max}")]
    VertexBufferStrideExceedsBackendRange { stride: u64, max: u64 },
    #[error("vertex attribute count overflow ({total} + {additional})")]
    VertexAttributeCountOverflow { total: usize, additional: usize },
    #[error("vertex attribute location {location} is duplicated")]
    DuplicateVertexAttributeLocation { location: u32 },
    #[error("vertex attribute location {location} exceeds limit {limit}")]
    VertexAttributeLocationExceedsLimit { location: u32, limit: u32 },
    #[error("vertex attribute location {location} offset {offset} is not aligned to {alignment}")]
    VertexAttributeOffsetMisaligned { location: u32, offset: u64, alignment: u64 },
    #[error("vertex attribute location {location} ({offset}..+{size}) exceeds vertex stride {stride}")]
    VertexAttributeExceedsStride {
        location: u32,
        offset: u64,
        size: u64,
        stride: u64,
    },
    #[error("vertex and shader buffers exhaust the {limit} backend slots")]
    VertexBufferSlotsExhausted { limit: u16 },
    #[error("vertex attribute format {format:?} is unsupported")]
    VertexAttributeFormatUnsupported { format: VertexFormat },
    #[error("topology {topology:?} conflicts with strip_index_format present={has_strip_index_format}")]
    StripIndexFormatMismatch {
        topology: PrimitiveTopology,
        has_strip_index_format: bool,
    },
    #[error("multiview mask must be nonzero")]
    ZeroMultiviewMask,
    #[error("sparse multiview mask {mask:#x} is unsupported; expected {expected:#x}")]
    SparseMultiviewMask { mask: u32, expected: u32 },
    #[error("render pipeline has no color or depth/stencil attachment")]
    RenderPipelineHasNoAttachments,
    #[error("color format {format:?} is not color-renderable")]
    ColorTargetFormatNotRenderable { format: TextureFormat },
    #[error("color target format {format:?} is not blendable")]
    ColorTargetFormatNotBlendable { format: TextureFormat },
    #[error("color attachment byte cost overflowed adding {format:?} to {total}")]
    ColorAttachmentByteCostOverflow { total: u32, format: TextureFormat },
    #[error("enabled depth state requires depth aspect, got {format:?}")]
    DepthStateWithoutDepthAspect { format: TextureFormat },
    #[error("depth format {format:?} requires depth_write_enabled")]
    DepthFormatMissingWriteEnabled { format: TextureFormat },
    #[error("depth writes or stencil depth-fail operations on {format:?} require depth_compare")]
    DepthCompareRequired { format: TextureFormat },
    #[error("enabled stencil state requires stencil aspect, got {format:?}")]
    StencilStateWithoutStencilAspect { format: TextureFormat },
    #[error("format {format:?} is not a renderable depth/stencil format")]
    InvalidDepthStencilFormat { format: TextureFormat },
    #[error("depth bias (slope_scale={slope_scale}, clamp={clamp}) must be finite")]
    NonFiniteDepthBias { slope_scale: f32, clamp: f32 },
    #[error("depth bias requires a triangle topology, got {topology:?}")]
    DepthBiasRequiresTriangleTopology { topology: PrimitiveTopology },
    #[error("depth bias clamp is unavailable on this device")]
    DepthBiasClampUnsupported,
    #[error("sample mask {mask:#x} must select every sample")]
    PartialSampleMaskUnsupported { mask: u64 },
    #[error("alpha-to-coverage requires multisampling, got {sample_count} sample")]
    AlphaToCoverageRequiresMultisampling { sample_count: u32 },
    #[error("alpha-to-coverage requires a vec4<f32> fragment output at location 0")]
    AlphaToCoverageRequiresVec4F32Output,
    #[error("min/max blend operations require One source and destination factors")]
    MinMaxBlendRequiresOneFactors,
    #[error("independent blend is unavailable and color target states differ")]
    IndependentBlendUnavailable,
    #[error("compute workgroup size {workgroup_size:?} overflows u32")]
    ComputeWorkgroupSizeOverflow { workgroup_size: [u32; 3] },
    #[error("shader entry point {entry_point:?} is absent from artifact ABI")]
    ShaderEntryPointAbsentFromAbi { entry_point: ShaderEntryPointId },
    #[error("shader entry point {entry_point:?} is {actual:?}, expected {expected:?}")]
    ShaderEntryPointStageMismatch {
        entry_point: ShaderEntryPointId,
        actual: ShaderStage,
        expected: ShaderStage,
    },
    #[error("pipeline constant ID {id} is duplicated")]
    DuplicatePipelineConstant { id: u32 },
    #[error("pipeline constant ID {id} is absent from artifact ABI")]
    PipelineConstantAbsentFromAbi { id: u32 },
    #[error("pipeline constant ID {id} is {actual:?}, expected {expected:?}")]
    PipelineConstantTypeMismatch {
        id: u32,
        actual: PipelineConstantType,
        expected: PipelineConstantType,
    },
    #[error("pipeline constant ID {id} differs from its baked value")]
    BakedPipelineConstantValueMismatch { id: u32 },
    #[error("artifact requires baked pipeline constant ID {id}")]
    MissingBakedPipelineConstant { id: u32 },
    #[error("immediate-data size {size} is not aligned to {alignment} bytes")]
    ImmediateDataSizeMisaligned { size: u32, alignment: u32 },
    #[error("selected shader stages require incompatible immediate-data sizes ({first} vs {second})")]
    IncompatibleStageImmediateDataSizes { first: u32, second: u32 },
    #[error("immediate-data size is {actual}, expected {expected}")]
    ImmediateDataSizeMismatch { actual: usize, expected: u32 },
    #[error("shader stages disagree about binding {group}:{binding}")]
    ShaderStagesDisagreeOnBinding { group: u32, binding: u32 },
    #[error("pipeline has {actual} bind groups, shader ABI references {required}")]
    PipelineBindGroupCountTooSmall { actual: usize, required: u32 },
    #[error("shader binding {group}:{binding} is absent from pipeline layout")]
    ShaderBindingAbsentFromLayout { group: u32, binding: u32 },
    #[error("binding {group}:{binding} visibility {actual:?} does not include {required:?}")]
    ShaderBindingVisibilityMismatch {
        group: u32,
        binding: u32,
        actual: ShaderStages,
        required: ShaderStages,
    },
    #[error("binding {group}:{binding} layout count {layout_count:?} disagrees with shader {shader_array:?}")]
    ShaderBindingArrayCountMismatch {
        group: u32,
        binding: u32,
        layout_count: Option<u32>,
        shader_array: ShaderBindingArray,
    },
    #[error("binding {group}:{binding} type does not match shader ABI")]
    ShaderBindingTypeMismatch { group: u32, binding: u32 },
    #[error("binding {group}:{binding} layout minimum {layout_minimum} is below shader requirement {shader_minimum}")]
    ShaderBindingMinimumSizeTooSmall {
        group: u32,
        binding: u32,
        layout_minimum: u64,
        shader_minimum: u64,
    },
    #[error(
        "filtering sampler {sampler_group}:{sampler_binding} is paired with \
         unfilterable texture {texture_group}:{texture_binding}"
    )]
    FilteringSamplerPairedWithUnfilterableTexture {
        sampler_group: u32,
        sampler_binding: u32,
        texture_group: u32,
        texture_binding: u32,
    },
    #[error("point-list pipelines require the vertex entry point to write PointSize")]
    PointListRequiresPointSizeOutput,
    #[error("fragment input location {location} is absent from vertex outputs")]
    FragmentInputMissingVertexOutput { location: u32 },
    #[error("fragment input location {location} is incompatible with vertex output")]
    FragmentInputIncompatibleWithVertexOutput { location: u32 },
    #[error("fragment entry point writing FragDepth requires a depth attachment")]
    FragDepthOutputRequiresDepthAttachment,
    #[error("vertex input location {location} has no vertex attribute")]
    VertexInputMissingAttribute { location: u32 },
    #[error("vertex attribute location {location} format {format:?} has incompatible scalar type")]
    VertexAttributeIncompatibleScalarType { location: u32, format: VertexFormat },
    #[error("fragment output location {location} is incompatible with color format {format:?}")]
    FragmentOutputIncompatibleWithColorTarget { location: u32, format: TextureFormat },
    #[error(
        "dual-source blending requires one color target (got {target_count}) \
         and dual-source shader output ({shader_dual_source})"
    )]
    DualSourceBlendingMismatch {
        target_count: usize,
        shader_dual_source: bool,
    },

    // Render pass attachments
    #[error("render pass has no attachments")]
    RenderPassHasNoAttachments,
    #[error("{attachment} must select exactly one mip level, got {mip_level_count}")]
    AttachmentViewNotSingleMip {
        attachment: &'static str,
        mip_level_count: u32,
    },
    #[error("{attachment} must use a 2D or 2D-array view, got {dimension:?}")]
    AttachmentViewInvalidDimension {
        attachment: &'static str,
        dimension: TextureViewDimension,
    },
    #[error("depth/stencil attachment has no operations")]
    DepthStencilAttachmentHasNoOps,
    #[error("depth/stencil operations target an aspect absent from ({format:?}, {aspect:?})")]
    DepthStencilOpsTargetAbsentAspect {
        format: TextureFormat,
        aspect: TextureAspect,
    },
    #[error("depth clear value {value} must be finite and in 0.0..=1.0")]
    InvalidDepthClearValue { value: f32 },
    #[error(
        "resolve source ({source_format:?}, {source_samples} samples) is incompatible \
         with target ({destination_format:?}, {destination_samples} samples)"
    )]
    IncompatibleResolveAttachment {
        source_format: TextureFormat,
        destination_format: TextureFormat,
        source_samples: u32,
        destination_samples: u32,
    },
    #[error(
        "render attachment ({actual_extent:?}, {actual_samples} samples, {actual_layers} layers) \
         differs from ({expected_extent:?}, {expected_samples} samples, {expected_layers} layers)"
    )]
    RenderAttachmentGeometryMismatch {
        expected_extent: [u32; 2],
        actual_extent: [u32; 2],
        expected_samples: u32,
        actual_samples: u32,
        expected_layers: u32,
        actual_layers: u32,
    },
    #[error("render attachment subresources overlap at mip {mip_level}, layer {array_layer}")]
    OverlappingRenderAttachments { mip_level: u32, array_layer: u32 },
    #[error("array-layer render attachment ({layers} layers) requires multiview")]
    ArrayAttachmentRequiresMultiview { layers: u32 },
    #[error("render attachment layer count {layers} is invalid for multiview")]
    InvalidMultiviewLayerCount { layers: u32 },
    #[error("multiview mask {mask:#x} (expected {expected:#x}) for {layers} layers exceeds limit {max_views}")]
    InvalidMultiviewMaskForLayers {
        mask: u32,
        expected: u32,
        layers: u32,
        max_views: u32,
    },
    #[error("color clear values must be finite")]
    NonFiniteColorClear,

    // Transfer, copy & query resolve
    #[error("buffer row stride {bytes_per_row} is not a multiple of block size {block_bytes}")]
    BufferRowStrideNotBlockAligned { bytes_per_row: u32, block_bytes: u32 },
    #[error("transfer layout {field} arithmetic overflowed")]
    TransferLayoutArithmeticOverflow { field: &'static str },
    #[error("transfer layout {field} ({value}) exceeds supported range")]
    TransferLayoutExceedsRange { field: &'static str, value: u64 },
    #[error("query resolve offset {offset} is not aligned to {alignment}")]
    QueryResolveOffsetMisaligned { offset: u64, alignment: u64 },
    #[error("query resolve range {offset}..+{size} exceeds destination buffer size {buffer_size}")]
    QueryResolveDestinationOutOfBounds { offset: u64, size: u64, buffer_size: u64 },
    #[error("query resolve destination lacks QUERY_RESOLVE usage (has {usage:?})")]
    QueryResolveMissingUsage { usage: BufferUsages },

    // Submission, readback & timestamps
    #[error("query set must contain timestamps, got {actual:?}")]
    QuerySetNotTimestamps { actual: QueryType },
    #[error("query range {start}..{end} is empty or exceeds query set count {count}")]
    QueryRangeOutOfBounds { start: u32, end: u32, count: u32 },
    #[error(
        "submission {} has not been submitted (latest: {:?})",
        .requested.value(), .latest.map(SubmissionId::value)
    )]
    SubmissionNotSubmitted {
        requested: SubmissionId,
        latest: Option<SubmissionId>,
    },
    #[error("query set already has a different pending timestamp readback")]
    PendingTimestampReadbackConflict,
    #[error(
        "timestamp slot {slot} was rewritten at submission {} after requested {}",
        .written_at.value(), .requested_after.value()
    )]
    TimestampSlotRewrittenAfterSubmission {
        slot: u32,
        written_at: SubmissionId,
        requested_after: SubmissionId,
    },
    #[error("timestamp slot {slot} has not been submitted")]
    TimestampSlotNotSubmitted { slot: u32 },
    #[error("cannot destroy a buffer reserved for readback")]
    ReadbackBufferDestroyedWhileReserved,
    #[error("buffer readback range {start}..{end} is empty or reversed")]
    BufferReadbackRangeEmptyOrReversed { start: u64, end: u64 },
    #[error("buffer readback range {start}..{end} does not satisfy alignments ({start_alignment}, {end_alignment})")]
    BufferReadbackRangeMisaligned {
        start: u64,
        end: u64,
        start_alignment: u64,
        end_alignment: u64,
    },
    #[error("buffer readback end {end} exceeds buffer size {buffer_size}")]
    BufferReadbackRangeExceedsBuffer { end: u64, buffer_size: u64 },
    #[error("buffer already has an active readback")]
    BufferAlreadyHasActiveReadback,

    // Surface & presentation
    #[error("raw {kind} handle is not supported by raw-window-handle")]
    RawWindowHandleNotSupported { kind: &'static str },
    #[error("raw {kind} handle is unavailable")]
    RawWindowHandleUnavailable { kind: &'static str },
    #[error("{platform} display handle is null")]
    NullNativeDisplayHandle { platform: &'static str },
    #[error("window handle is unsupported by {backend}")]
    UnsupportedWindowHandle { backend: &'static str },
    #[error("selected device cannot present to this surface")]
    SurfacePresentationUnsupported,
    #[error("surface extent {width}x{height} must be nonzero")]
    ZeroSurfaceExtent { width: u32, height: u32 },
    #[error("surface usage must be nonzero")]
    EmptySurfaceUsage,
    #[error("desired maximum frame latency must be nonzero")]
    ZeroSurfaceFrameLatency,
    #[error("desired maximum frame latency {requested} is outside {min}..={max}")]
    SurfaceFrameLatencyOutOfRange { requested: u32, min: u32, max: u32 },
    #[error("surface format {format:?} is not a color format")]
    SurfaceFormatNotColor { format: TextureFormat },
    #[error("surface format {format:?} is not supported")]
    SurfaceFormatUnsupported { format: TextureFormat },
    #[error("present mode {mode:?} is not supported by surface")]
    SurfacePresentModeUnsupported { mode: PresentMode },
    #[error("alpha mode {mode:?} is not supported by surface")]
    SurfaceAlphaModeUnsupported { mode: CompositeAlphaMode },
    #[error("surface usage {usage:?} is not supported")]
    SurfaceUsageUnsupported { usage: TextureUsages },
    #[error("surface already has an acquired frame")]
    SurfaceHasAcquiredFrame,
    #[error("surface must be configured before frame acquisition")]
    SurfaceNotConfigured,
    #[error("surface, token, and texture do not identify the same frame")]
    SurfaceFrameIdentityMismatch,
    #[error("transient surface texture does not belong to this frame")]
    SurfaceFrameTextureOwnershipMismatch,
    #[error("surface-frame textures are consumed only by present or discard")]
    SurfaceFrameTextureCannotBeDestroyed,
    #[error("surface frame was scheduled for presentation more than once")]
    DuplicateSurfaceFramePresentation,
    #[error("surface frame presentation was already scheduled")]
    SurfaceFramePresentationAlreadyScheduled,

    // Shared textures
    #[error("shared texture must be 2D, got {dimension:?}")]
    SharedTextureMustBe2d { dimension: TextureDimension },
    #[error("shared texture must have 1 layer, got {layers}")]
    SharedTextureMustBeSingleLayer { layers: u32 },
    #[error("shared texture must have 1 mip level, got {mip_level_count}")]
    SharedTextureMustBeSingleMip { mip_level_count: u32 },
    #[error("shared texture must have 1 sample, got {sample_count}")]
    SharedTextureMustBeSingleSample { sample_count: u32 },
    #[error("shared texture must have an uncompressed color format, got {format:?}")]
    SharedTextureFormatUnsupported { format: TextureFormat },
    #[error("shared texture cannot declare alternate view formats")]
    SharedTextureViewFormatsNotAllowed,
    #[error("shared texture cannot be a transient attachment")]
    SharedTextureCannotBeTransient,
    #[error("shared memory layout was not exported by a {backend} device")]
    SharedMemoryLayoutNotFromBackend { backend: &'static str },
    #[error("descriptor differs from the one the shared memory was exported with")]
    SharedTextureDescriptorMismatch,
    #[error("no memory type can hold the shared image")]
    SharedTextureNoCompatibleMemoryType,
    #[error("shared texture import requires a {expected} handle")]
    SharedMemoryHandleWrongKind { expected: &'static str },
    #[error("exported shared memory ({exported_size}B) cannot hold image requiring {required_size}B")]
    SharedMemoryAllocationIncompatible { required_size: u64, exported_size: u64 },
    #[error("Mach port names no IOSurface")]
    SharedMemoryMachPortMissingIOSurface,
    #[error("shared surface extent {actual:?} differs from descriptor extent {expected:?}")]
    SharedTextureExtentMismatch { expected: [u32; 2], actual: [usize; 2] },
}
