mod display;

#[cfg(test)]
#[path = "../tests/error/descriptor_display/mod.rs"]
mod display_tests;

use crate::{
    BufferUsages, CompositeAlphaMode, Extent3d, MemoryIntent, PipelineConstantType, PresentMode, PrimitiveTopology,
    QueryType, ShaderBindingArray, ShaderEntryPointId, ShaderStage, ShaderStages, StorageTextureAccess, SubmissionId,
    TextureAspect, TextureDimension, TextureFormat, TextureUsages, TextureViewDimension, VertexFormat,
};

#[derive(Debug, Clone, PartialEq)]
pub enum DescriptorValidationError {
    // Buffer & memory allocation
    ZeroBufferSize,
    EmptyBufferUsage,
    TransientMemoryOnBuffer,
    MapReadInvalidUsageCombination {
        usage: BufferUsages,
    },
    MapReadRequiresCpuReadback {
        memory: MemoryIntent,
    },
    ZeroStagingBufferSize,
    StagingNotReserved,
    BufferWriteOutOfBounds {
        offset: u64,
        length: usize,
        buffer_size: u64,
    },
    AllocationNotHostVisible,
    MappedAllocationRangeOutOfBounds {
        offset: usize,
        length: usize,
        allocation_size: u64,
    },

    // Texture & texture view
    ZeroTextureExtent {
        size: Extent3d,
    },
    ZeroTextureMipLevelCount,
    ZeroTextureSampleCount,
    EmptyTextureUsage,
    InvalidTextureExtentForDimension {
        dimension: TextureDimension,
        size: Extent3d,
    },
    TextureMipLevelCountExceedsMaximum {
        mip_level_count: u32,
        maximum: u32,
    },
    MultisampledTextureMultipleMips {
        sample_count: u32,
        mip_level_count: u32,
    },
    InvalidMultisampledTexture {
        sample_count: u32,
        dimension: TextureDimension,
        layers: u32,
        usage: TextureUsages,
    },
    FormatUnavailable {
        format: TextureFormat,
    },
    UnsupportedSampleCount {
        sample_count: u32,
    },
    FormatUnsupportedSampleCount {
        format: TextureFormat,
        sample_count: u32,
    },
    TextureExtentNotBlockAligned {
        format: TextureFormat,
        width: u32,
        height: u32,
        block_width: u32,
        block_height: u32,
    },
    Compressed3dTextureUnsupported {
        format: TextureFormat,
    },
    InvalidMultiPlanarTexture {
        format: TextureFormat,
        dimension: TextureDimension,
        size: Extent3d,
        mip_level_count: u32,
        sample_count: u32,
    },
    DuplicateViewFormat {
        format: TextureFormat,
    },
    IncompatibleViewFormat {
        texture_format: TextureFormat,
        view_format: TextureFormat,
    },
    TransientAttachmentInvalidUsage {
        usage: TextureUsages,
    },
    TextureExtentExceedsFormatLimit {
        extent: Extent3d,
        max_extent: Extent3d,
    },
    TextureLayersExceedFormatLimit {
        layers: u32,
        maximum: u32,
    },
    ZeroFormatResourceSizeLimit {
        format: TextureFormat,
    },
    TextureResourceSizeExceedsLimit {
        size: u64,
        maximum: u64,
    },
    TextureExceedsFramebufferLimits {
        extent: Extent3d,
        layers: u32,
        sample_count: u32,
    },
    TextureFormatMissingCopyFootprint {
        format: TextureFormat,
        aspect: TextureAspect,
    },
    TextureResourceSizeOverflow {
        format: TextureFormat,
    },
    TextureViewMipRangeOutOfBounds {
        base_mip_level: u32,
        mip_level_count: u32,
        texture_mip_level_count: u32,
    },
    TextureViewLayerRangeOutOfBounds {
        base_array_layer: u32,
        array_layer_count: u32,
        texture_layers: u32,
    },
    MultiPlanarViewRequiresPlaneAspect {
        format: TextureFormat,
        aspect: TextureAspect,
    },
    MultiPlanarViewFormatMismatch {
        aspect: TextureAspect,
        expected: TextureFormat,
        actual: TextureFormat,
    },
    TextureViewFormatNotDeclared {
        texture_format: TextureFormat,
        view_format: TextureFormat,
    },
    InvalidAspectForFormat {
        format: TextureFormat,
        aspect: TextureAspect,
    },
    IncompatibleTextureViewDimension {
        texture_dimension: TextureDimension,
        view_dimension: TextureViewDimension,
        base_array_layer: u32,
        array_layer_count: u32,
    },
    NativeTextureViewCreationRejected {
        format: TextureFormat,
        dimension: TextureViewDimension,
    },

    // Sampler & query set
    InvalidSamplerLodRange {
        lod_min_clamp: f32,
        lod_max_clamp: f32,
    },
    ZeroSamplerAnisotropy,
    SamplerAnisotropyExceedsLimit {
        requested: u16,
        limit: f32,
    },
    AnisotropicSamplerRequiresLinearFiltering {
        max_anisotropy: u16,
    },
    SamplerBorderColorMismatch {
        uses_border_address_mode: bool,
        has_border_color: bool,
    },
    ZeroQueryCount,
    QueryCountExceedsLimit {
        count: u32,
        limit: u32,
    },
    QueryStorageSizeOverflow {
        count: u32,
    },

    // Bind group layout & bind group
    DuplicateBindingNumber {
        binding: u32,
    },
    EmptyBindingVisibility {
        binding: u32,
    },
    UnknownBindingVisibilityBits {
        binding: u32,
        bits: u8,
    },
    BindingArrayMixedWithDynamicBuffer,
    ZeroBindingArrayCount {
        binding: u32,
    },
    BindingArrayWithDynamicOffset {
        binding: u32,
    },
    ZeroMinBindingSize {
        binding: u32,
    },
    StorageTextureUnsupportedAccess {
        binding: u32,
        format: TextureFormat,
        access: StorageTextureAccess,
    },
    BindGroupEntryCountMismatch {
        actual: usize,
        expected: usize,
    },
    BindGroupEntryAbsentFromLayout {
        binding: u32,
    },
    BindGroupResourceKindMismatch {
        binding: u32,
    },
    BindGroupArrayShapeMismatch {
        binding: u32,
        expected_count: Option<u32>,
        actual_count: Option<usize>,
    },
    BufferBindingOffsetMisaligned {
        binding: u32,
        offset: u64,
        alignment: u64,
    },
    ZeroBufferBindingSize {
        binding: u32,
    },
    BufferBindingRangeOverflow {
        binding: u32,
        offset: u64,
        size: u64,
    },
    BufferBindingRangeOutOfBounds {
        binding: u32,
        offset: u64,
        size: u64,
        buffer_size: u64,
    },
    BufferBindingBelowMinimumSize {
        binding: u32,
        size: u64,
        minimum: u64,
    },
    StorageBufferBindingSizeMisaligned {
        binding: u32,
        size: u64,
        alignment: u64,
    },
    ComparisonBindingRequiresComparisonSampler {
        binding: u32,
    },
    NonComparisonBindingWithComparisonSampler {
        binding: u32,
    },
    NonFilteringBindingRequiresNearestSampler {
        binding: u32,
    },
    SampledTextureBindingMismatch {
        binding: u32,
        view_format: TextureFormat,
        view_dimension: TextureViewDimension,
        sample_count: u32,
    },
    StorageTextureBindingLacksUsage {
        binding: u32,
        usage: TextureUsages,
    },
    StorageTextureBindingMismatch {
        binding: u32,
        expected_format: TextureFormat,
        actual_format: TextureFormat,
        expected_dimension: TextureViewDimension,
        actual_dimension: TextureViewDimension,
        mip_level_count: u32,
        sample_count: u32,
    },
    DynamicBufferBindingMustBeSingular {
        binding: u32,
    },
    UnpreparedBindingArray {
        kind: &'static str,
    },
    DescriptorPoolSizeOverflow,
    ResourceArrayUnsupportedByBackend {
        binding: u32,
    },
    SizedBindingExceedsU32 {
        group: u32,
        binding: u32,
        size: u64,
    },

    // Render & compute pipelines & shader interface
    ZeroVertexBufferStride,
    VertexBufferStrideMisaligned {
        stride: u64,
        alignment: u64,
    },
    VertexBufferStrideExceedsBackendRange {
        stride: u64,
        max: u64,
    },
    VertexAttributeCountOverflow {
        total: usize,
        additional: usize,
    },
    DuplicateVertexAttributeLocation {
        location: u32,
    },
    VertexAttributeLocationExceedsLimit {
        location: u32,
        limit: u32,
    },
    VertexAttributeOffsetMisaligned {
        location: u32,
        offset: u64,
        alignment: u64,
    },
    VertexAttributeExceedsStride {
        location: u32,
        offset: u64,
        size: u64,
        stride: u64,
    },
    VertexBufferSlotsExhausted {
        limit: u16,
    },
    VertexAttributeFormatUnsupported {
        format: VertexFormat,
    },
    StripIndexFormatMismatch {
        topology: PrimitiveTopology,
        has_strip_index_format: bool,
    },
    ZeroMultiviewMask,
    SparseMultiviewMask {
        mask: u32,
        expected: u32,
    },
    RenderPipelineHasNoAttachments,
    ColorTargetFormatNotRenderable {
        format: TextureFormat,
    },
    ColorTargetFormatNotBlendable {
        format: TextureFormat,
    },
    ColorAttachmentByteCostOverflow {
        total: u32,
        format: TextureFormat,
    },
    DepthStateWithoutDepthAspect {
        format: TextureFormat,
    },
    DepthFormatMissingWriteEnabled {
        format: TextureFormat,
    },
    DepthCompareRequired {
        format: TextureFormat,
    },
    StencilStateWithoutStencilAspect {
        format: TextureFormat,
    },
    InvalidDepthStencilFormat {
        format: TextureFormat,
    },
    NonFiniteDepthBias {
        slope_scale: f32,
        clamp: f32,
    },
    DepthBiasRequiresTriangleTopology {
        topology: PrimitiveTopology,
    },
    DepthBiasClampUnsupported,
    PartialSampleMaskUnsupported {
        mask: u64,
    },
    AlphaToCoverageRequiresMultisampling {
        sample_count: u32,
    },
    AlphaToCoverageRequiresVec4F32Output,
    MinMaxBlendRequiresOneFactors,
    IndependentBlendUnavailable,
    ComputeWorkgroupSizeOverflow {
        workgroup_size: [u32; 3],
    },
    ShaderEntryPointAbsentFromAbi {
        entry_point: ShaderEntryPointId,
    },
    ShaderEntryPointStageMismatch {
        entry_point: ShaderEntryPointId,
        actual: ShaderStage,
        expected: ShaderStage,
    },
    DuplicatePipelineConstant {
        id: u32,
    },
    PipelineConstantAbsentFromAbi {
        id: u32,
    },
    PipelineConstantTypeMismatch {
        id: u32,
        actual: PipelineConstantType,
        expected: PipelineConstantType,
    },
    BakedPipelineConstantValueMismatch {
        id: u32,
    },
    MissingBakedPipelineConstant {
        id: u32,
    },
    ImmediateDataSizeMisaligned {
        size: u32,
        alignment: u32,
    },
    IncompatibleStageImmediateDataSizes {
        first: u32,
        second: u32,
    },
    ImmediateDataSizeMismatch {
        actual: usize,
        expected: u32,
    },
    ShaderStagesDisagreeOnBinding {
        group: u32,
        binding: u32,
    },
    PipelineBindGroupCountTooSmall {
        actual: usize,
        required: u32,
    },
    ShaderBindingAbsentFromLayout {
        group: u32,
        binding: u32,
    },
    ShaderBindingVisibilityMismatch {
        group: u32,
        binding: u32,
        actual: ShaderStages,
        required: ShaderStages,
    },
    ShaderBindingArrayCountMismatch {
        group: u32,
        binding: u32,
        layout_count: Option<u32>,
        shader_array: ShaderBindingArray,
    },
    ShaderBindingTypeMismatch {
        group: u32,
        binding: u32,
    },
    ShaderBindingMinimumSizeTooSmall {
        group: u32,
        binding: u32,
        layout_minimum: u64,
        shader_minimum: u64,
    },
    FilteringSamplerPairedWithUnfilterableTexture {
        sampler_group: u32,
        sampler_binding: u32,
        texture_group: u32,
        texture_binding: u32,
    },
    PointListRequiresPointSizeOutput,
    FragmentInputMissingVertexOutput {
        location: u32,
    },
    FragmentInputIncompatibleWithVertexOutput {
        location: u32,
    },
    FragDepthOutputRequiresDepthAttachment,
    VertexInputMissingAttribute {
        location: u32,
    },
    VertexAttributeIncompatibleScalarType {
        location: u32,
        format: VertexFormat,
    },
    FragmentOutputIncompatibleWithColorTarget {
        location: u32,
        format: TextureFormat,
    },
    DualSourceBlendingMismatch {
        target_count: usize,
        shader_dual_source: bool,
    },

    // Render pass attachments
    RenderPassHasNoAttachments,
    AttachmentViewNotSingleMip {
        attachment: &'static str,
        mip_level_count: u32,
    },
    AttachmentViewInvalidDimension {
        attachment: &'static str,
        dimension: TextureViewDimension,
    },
    DepthStencilAttachmentHasNoOps,
    DepthStencilOpsTargetAbsentAspect {
        format: TextureFormat,
        aspect: TextureAspect,
    },
    InvalidDepthClearValue {
        value: f32,
    },
    IncompatibleResolveAttachment {
        source_format: TextureFormat,
        destination_format: TextureFormat,
        source_samples: u32,
        destination_samples: u32,
    },
    RenderAttachmentGeometryMismatch {
        expected_extent: [u32; 2],
        actual_extent: [u32; 2],
        expected_samples: u32,
        actual_samples: u32,
        expected_layers: u32,
        actual_layers: u32,
    },
    OverlappingRenderAttachments {
        mip_level: u32,
        array_layer: u32,
    },
    ArrayAttachmentRequiresMultiview {
        layers: u32,
    },
    InvalidMultiviewLayerCount {
        layers: u32,
    },
    InvalidMultiviewMaskForLayers {
        mask: u32,
        expected: u32,
        layers: u32,
        max_views: u32,
    },
    NonFiniteColorClear,

    // Transfer, copy & query resolve
    BufferRowStrideNotBlockAligned {
        bytes_per_row: u32,
        block_bytes: u32,
    },
    TransferLayoutArithmeticOverflow {
        field: &'static str,
    },
    TransferLayoutExceedsRange {
        field: &'static str,
        value: u64,
    },
    QueryResolveOffsetMisaligned {
        offset: u64,
        alignment: u64,
    },
    QueryResolveDestinationOutOfBounds {
        offset: u64,
        size: u64,
        buffer_size: u64,
    },
    QueryResolveMissingUsage {
        usage: BufferUsages,
    },

    // Submission, readback & timestamps
    QuerySetNotTimestamps {
        actual: QueryType,
    },
    QueryRangeOutOfBounds {
        start: u32,
        end: u32,
        count: u32,
    },
    SubmissionNotSubmitted {
        requested: SubmissionId,
        latest: Option<SubmissionId>,
    },
    PendingTimestampReadbackConflict,
    TimestampSlotRewrittenAfterSubmission {
        slot: u32,
        written_at: SubmissionId,
        requested_after: SubmissionId,
    },
    TimestampSlotNotSubmitted {
        slot: u32,
    },
    ReadbackBufferDestroyedWhileReserved,
    BufferReadbackRangeEmptyOrReversed {
        start: u64,
        end: u64,
    },
    BufferReadbackRangeMisaligned {
        start: u64,
        end: u64,
        start_alignment: u64,
        end_alignment: u64,
    },
    BufferReadbackRangeExceedsBuffer {
        end: u64,
        buffer_size: u64,
    },
    BufferAlreadyHasActiveReadback,

    // Surface & presentation
    RawWindowHandleNotSupported {
        kind: &'static str,
    },
    RawWindowHandleUnavailable {
        kind: &'static str,
    },
    NullNativeDisplayHandle {
        platform: &'static str,
    },
    UnsupportedWindowHandle {
        backend: &'static str,
    },
    SurfacePresentationUnsupported,
    ZeroSurfaceExtent {
        width: u32,
        height: u32,
    },
    EmptySurfaceUsage,
    ZeroSurfaceFrameLatency,
    SurfaceFrameLatencyOutOfRange {
        requested: u32,
        min: u32,
        max: u32,
    },
    SurfaceFormatNotColor {
        format: TextureFormat,
    },
    SurfaceFormatUnsupported {
        format: TextureFormat,
    },
    SurfacePresentModeUnsupported {
        mode: PresentMode,
    },
    SurfaceAlphaModeUnsupported {
        mode: CompositeAlphaMode,
    },
    SurfaceUsageUnsupported {
        usage: TextureUsages,
    },
    SurfaceHasAcquiredFrame,
    SurfaceNotConfigured,
    SurfaceFrameIdentityMismatch,
    SurfaceFrameTextureOwnershipMismatch,
    SurfaceFrameTextureCannotBeDestroyed,
    DuplicateSurfaceFramePresentation,
    SurfaceFramePresentationAlreadyScheduled,

    // Shared textures
    SharedTextureMustBe2d {
        dimension: TextureDimension,
    },
    SharedTextureMustBeSingleLayer {
        layers: u32,
    },
    SharedTextureMustBeSingleMip {
        mip_level_count: u32,
    },
    SharedTextureMustBeSingleSample {
        sample_count: u32,
    },
    SharedTextureFormatUnsupported {
        format: TextureFormat,
    },
    SharedTextureViewFormatsNotAllowed,
    SharedTextureCannotBeTransient,
    SharedMemoryLayoutNotFromBackend {
        backend: &'static str,
    },
    SharedTextureDescriptorMismatch,
    SharedTextureNoCompatibleMemoryType,
    SharedMemoryHandleWrongKind {
        expected: &'static str,
    },
    SharedMemoryAllocationIncompatible {
        required_size: u64,
        exported_size: u64,
    },
    SharedMemoryMachPortMissingIOSurface,
    SharedTextureExtentMismatch {
        expected: [u32; 2],
        actual: [usize; 2],
    },
}
