mod pipeline;
mod resources;
mod transfer;

use std::{error::Error, fmt};

use super::DescriptorValidationError;

impl fmt::Display for DescriptorValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ZeroBufferSize { .. }
            | Self::EmptyBufferUsage { .. }
            | Self::TransientMemoryOnBuffer { .. }
            | Self::MapReadInvalidUsageCombination { .. }
            | Self::MapReadRequiresCpuReadback { .. }
            | Self::ZeroStagingBufferSize { .. }
            | Self::StagingNotReserved { .. }
            | Self::BufferWriteOutOfBounds { .. }
            | Self::AllocationNotHostVisible { .. }
            | Self::MappedAllocationRangeOutOfBounds { .. } => self.fmt_buffer_and_memory(f),
            Self::ZeroTextureExtent { .. }
            | Self::ZeroTextureMipLevelCount { .. }
            | Self::ZeroTextureSampleCount { .. }
            | Self::EmptyTextureUsage { .. }
            | Self::InvalidTextureExtentForDimension { .. }
            | Self::TextureMipLevelCountExceedsMaximum { .. }
            | Self::MultisampledTextureMultipleMips { .. }
            | Self::InvalidMultisampledTexture { .. }
            | Self::FormatUnavailable { .. }
            | Self::UnsupportedSampleCount { .. }
            | Self::FormatUnsupportedSampleCount { .. }
            | Self::TextureExtentNotBlockAligned { .. }
            | Self::Compressed3dTextureUnsupported { .. }
            | Self::InvalidMultiPlanarTexture { .. }
            | Self::DuplicateViewFormat { .. }
            | Self::IncompatibleViewFormat { .. }
            | Self::TransientAttachmentInvalidUsage { .. }
            | Self::TextureExtentExceedsFormatLimit { .. }
            | Self::TextureLayersExceedFormatLimit { .. }
            | Self::ZeroFormatResourceSizeLimit { .. }
            | Self::TextureResourceSizeExceedsLimit { .. }
            | Self::TextureExceedsFramebufferLimits { .. }
            | Self::TextureFormatMissingCopyFootprint { .. }
            | Self::TextureResourceSizeOverflow { .. }
            | Self::TextureViewMipRangeOutOfBounds { .. }
            | Self::TextureViewLayerRangeOutOfBounds { .. }
            | Self::MultiPlanarViewRequiresPlaneAspect { .. }
            | Self::MultiPlanarViewFormatMismatch { .. }
            | Self::TextureViewFormatNotDeclared { .. }
            | Self::InvalidAspectForFormat { .. }
            | Self::IncompatibleTextureViewDimension { .. }
            | Self::NativeTextureViewCreationRejected { .. } => self.fmt_texture(f),
            Self::InvalidSamplerLodRange { .. }
            | Self::ZeroSamplerAnisotropy { .. }
            | Self::SamplerAnisotropyExceedsLimit { .. }
            | Self::AnisotropicSamplerRequiresLinearFiltering { .. }
            | Self::SamplerBorderColorMismatch { .. }
            | Self::ZeroQueryCount { .. }
            | Self::QueryCountExceedsLimit { .. }
            | Self::QueryStorageSizeOverflow { .. } => self.fmt_sampler_and_query(f),
            Self::DuplicateBindingNumber { .. }
            | Self::EmptyBindingVisibility { .. }
            | Self::UnknownBindingVisibilityBits { .. }
            | Self::BindingArrayMixedWithDynamicBuffer { .. }
            | Self::ZeroBindingArrayCount { .. }
            | Self::BindingArrayWithDynamicOffset { .. }
            | Self::ZeroMinBindingSize { .. }
            | Self::StorageTextureUnsupportedAccess { .. }
            | Self::BindGroupEntryCountMismatch { .. }
            | Self::BindGroupEntryAbsentFromLayout { .. }
            | Self::BindGroupResourceKindMismatch { .. }
            | Self::BindGroupArrayShapeMismatch { .. }
            | Self::BufferBindingOffsetMisaligned { .. }
            | Self::ZeroBufferBindingSize { .. }
            | Self::BufferBindingRangeOverflow { .. }
            | Self::BufferBindingRangeOutOfBounds { .. }
            | Self::BufferBindingBelowMinimumSize { .. }
            | Self::StorageBufferBindingSizeMisaligned { .. }
            | Self::ComparisonBindingRequiresComparisonSampler { .. }
            | Self::NonComparisonBindingWithComparisonSampler { .. }
            | Self::NonFilteringBindingRequiresNearestSampler { .. }
            | Self::SampledTextureBindingMismatch { .. }
            | Self::StorageTextureBindingLacksUsage { .. }
            | Self::StorageTextureBindingMismatch { .. }
            | Self::DynamicBufferBindingMustBeSingular { .. }
            | Self::UnpreparedBindingArray { .. }
            | Self::DescriptorPoolSizeOverflow { .. }
            | Self::ResourceArrayUnsupportedByBackend { .. }
            | Self::SizedBindingExceedsU32 { .. } => self.fmt_bind_group(f),
            Self::ZeroVertexBufferStride { .. }
            | Self::VertexBufferStrideMisaligned { .. }
            | Self::VertexBufferStrideExceedsBackendRange { .. }
            | Self::VertexAttributeCountOverflow { .. }
            | Self::DuplicateVertexAttributeLocation { .. }
            | Self::VertexAttributeLocationExceedsLimit { .. }
            | Self::VertexAttributeOffsetMisaligned { .. }
            | Self::VertexAttributeExceedsStride { .. }
            | Self::VertexBufferSlotsExhausted { .. }
            | Self::VertexAttributeFormatUnsupported { .. }
            | Self::StripIndexFormatMismatch { .. }
            | Self::ZeroMultiviewMask { .. }
            | Self::SparseMultiviewMask { .. }
            | Self::RenderPipelineHasNoAttachments { .. }
            | Self::ColorTargetFormatNotRenderable { .. }
            | Self::ColorTargetFormatNotBlendable { .. }
            | Self::ColorAttachmentByteCostOverflow { .. }
            | Self::DepthStateWithoutDepthAspect { .. }
            | Self::DepthFormatMissingWriteEnabled { .. }
            | Self::DepthCompareRequired { .. }
            | Self::StencilStateWithoutStencilAspect { .. }
            | Self::InvalidDepthStencilFormat { .. }
            | Self::NonFiniteDepthBias { .. }
            | Self::DepthBiasRequiresTriangleTopology { .. }
            | Self::DepthBiasClampUnsupported { .. }
            | Self::PartialSampleMaskUnsupported { .. }
            | Self::AlphaToCoverageRequiresMultisampling { .. }
            | Self::AlphaToCoverageRequiresVec4F32Output { .. }
            | Self::MinMaxBlendRequiresOneFactors { .. }
            | Self::IndependentBlendUnavailable { .. }
            | Self::ComputeWorkgroupSizeOverflow { .. } => self.fmt_render_pipeline_state(f),
            Self::ShaderEntryPointAbsentFromAbi { .. }
            | Self::ShaderEntryPointStageMismatch { .. }
            | Self::DuplicatePipelineConstant { .. }
            | Self::PipelineConstantAbsentFromAbi { .. }
            | Self::PipelineConstantTypeMismatch { .. }
            | Self::BakedPipelineConstantValueMismatch { .. }
            | Self::MissingBakedPipelineConstant { .. }
            | Self::ImmediateDataSizeMisaligned { .. }
            | Self::IncompatibleStageImmediateDataSizes { .. }
            | Self::ImmediateDataSizeMismatch { .. }
            | Self::ShaderStagesDisagreeOnBinding { .. }
            | Self::PipelineBindGroupCountTooSmall { .. }
            | Self::ShaderBindingAbsentFromLayout { .. }
            | Self::ShaderBindingVisibilityMismatch { .. }
            | Self::ShaderBindingArrayCountMismatch { .. }
            | Self::ShaderBindingTypeMismatch { .. }
            | Self::ShaderBindingMinimumSizeTooSmall { .. }
            | Self::FilteringSamplerPairedWithUnfilterableTexture { .. }
            | Self::PointListRequiresPointSizeOutput { .. }
            | Self::FragmentInputMissingVertexOutput { .. }
            | Self::FragmentInputIncompatibleWithVertexOutput { .. }
            | Self::FragDepthOutputRequiresDepthAttachment { .. }
            | Self::VertexInputMissingAttribute { .. }
            | Self::VertexAttributeIncompatibleScalarType { .. }
            | Self::FragmentOutputIncompatibleWithColorTarget { .. }
            | Self::DualSourceBlendingMismatch { .. } => self.fmt_shader_interface(f),
            Self::RenderPassHasNoAttachments { .. }
            | Self::AttachmentViewNotSingleMip { .. }
            | Self::AttachmentViewInvalidDimension { .. }
            | Self::DepthStencilAttachmentHasNoOps { .. }
            | Self::DepthStencilOpsTargetAbsentAspect { .. }
            | Self::InvalidDepthClearValue { .. }
            | Self::IncompatibleResolveAttachment { .. }
            | Self::RenderAttachmentGeometryMismatch { .. }
            | Self::OverlappingRenderAttachments { .. }
            | Self::ArrayAttachmentRequiresMultiview { .. }
            | Self::InvalidMultiviewLayerCount { .. }
            | Self::InvalidMultiviewMaskForLayers { .. }
            | Self::NonFiniteColorClear { .. } => self.fmt_render_pass(f),
            Self::BufferRowStrideNotBlockAligned { .. }
            | Self::TransferLayoutArithmeticOverflow { .. }
            | Self::TransferLayoutExceedsRange { .. }
            | Self::QueryResolveOffsetMisaligned { .. }
            | Self::QueryResolveDestinationOutOfBounds { .. }
            | Self::QueryResolveMissingUsage { .. }
            | Self::QuerySetNotTimestamps { .. }
            | Self::QueryRangeOutOfBounds { .. }
            | Self::SubmissionNotSubmitted { .. }
            | Self::PendingTimestampReadbackConflict { .. }
            | Self::TimestampSlotRewrittenAfterSubmission { .. }
            | Self::TimestampSlotNotSubmitted { .. }
            | Self::ReadbackBufferDestroyedWhileReserved { .. }
            | Self::BufferReadbackRangeEmptyOrReversed { .. }
            | Self::BufferReadbackRangeMisaligned { .. }
            | Self::BufferReadbackRangeExceedsBuffer { .. }
            | Self::BufferAlreadyHasActiveReadback { .. } => self.fmt_transfer_and_submission(f),
            Self::RawWindowHandleNotSupported { .. }
            | Self::RawWindowHandleUnavailable { .. }
            | Self::NullNativeDisplayHandle { .. }
            | Self::UnsupportedWindowHandle { .. }
            | Self::SurfacePresentationUnsupported { .. }
            | Self::ZeroSurfaceExtent { .. }
            | Self::EmptySurfaceUsage { .. }
            | Self::ZeroSurfaceFrameLatency { .. }
            | Self::SurfaceFrameLatencyOutOfRange { .. }
            | Self::SurfaceFormatNotColor { .. }
            | Self::SurfaceFormatUnsupported { .. }
            | Self::SurfacePresentModeUnsupported { .. }
            | Self::SurfaceAlphaModeUnsupported { .. }
            | Self::SurfaceUsageUnsupported { .. }
            | Self::SurfaceHasAcquiredFrame { .. }
            | Self::SurfaceNotConfigured { .. }
            | Self::SurfaceFrameIdentityMismatch { .. }
            | Self::SurfaceFrameTextureOwnershipMismatch { .. }
            | Self::SurfaceFrameTextureCannotBeDestroyed { .. }
            | Self::DuplicateSurfaceFramePresentation { .. }
            | Self::SurfaceFramePresentationAlreadyScheduled { .. } => self.fmt_surface(f),
            Self::SharedTextureMustBe2d { .. }
            | Self::SharedTextureMustBeSingleLayer { .. }
            | Self::SharedTextureMustBeSingleMip { .. }
            | Self::SharedTextureMustBeSingleSample { .. }
            | Self::SharedTextureFormatUnsupported { .. }
            | Self::SharedTextureViewFormatsNotAllowed { .. }
            | Self::SharedTextureCannotBeTransient { .. }
            | Self::SharedMemoryLayoutNotFromBackend { .. }
            | Self::SharedTextureDescriptorMismatch { .. }
            | Self::SharedTextureNoCompatibleMemoryType { .. }
            | Self::SharedMemoryHandleWrongKind { .. }
            | Self::SharedMemoryAllocationIncompatible { .. }
            | Self::SharedMemoryMachPortMissingIOSurface { .. }
            | Self::SharedTextureExtentMismatch { .. } => self.fmt_shared_texture(f),
        }
    }
}

impl Error for DescriptorValidationError {}
