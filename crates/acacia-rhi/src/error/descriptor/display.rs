use std::{error::Error, fmt};

use super::DescriptorValidationError;

impl fmt::Display for DescriptorValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            // Buffer & memory allocation
            Self::ZeroBufferSize => f.write_str("buffer size must be nonzero"),
            Self::EmptyBufferUsage => f.write_str("buffer usage must be nonzero"),
            Self::TransientMemoryOnBuffer => f.write_str("transient attachment memory is only valid for textures"),
            Self::MapReadInvalidUsageCombination { usage } => {
                write!(f, "MAP_READ may only be combined with COPY_DST, got {usage:?}")
            }
            Self::MapReadRequiresCpuReadback { memory } => {
                write!(f, "MAP_READ requires CpuReadback memory intent, got {memory:?}")
            }
            Self::ZeroStagingBufferSize => f.write_str("staging buffer size must be nonzero"),
            Self::StagingNotReserved => f.write_str("buffer write was recorded without reserved staging"),
            Self::BufferWriteOutOfBounds {
                offset,
                length,
                buffer_size,
            } => write!(
                f,
                "buffer write at offset {offset} of length {length} exceeds buffer size {buffer_size}"
            ),
            Self::AllocationNotHostVisible => f.write_str("cannot map memory that is not host-visible"),
            Self::MappedAllocationRangeOutOfBounds {
                offset,
                length,
                allocation_size,
            } => write!(
                f,
                "mapped range {offset}..+{length} exceeds allocation size {allocation_size}"
            ),

            // Texture & texture view
            Self::ZeroTextureExtent { size } => write!(f, "texture extent {size:?} must be nonzero"),
            Self::ZeroTextureMipLevelCount => f.write_str("texture mip level count must be nonzero"),
            Self::ZeroTextureSampleCount => f.write_str("texture sample count must be nonzero"),
            Self::EmptyTextureUsage => f.write_str("texture usage must be nonzero"),
            Self::InvalidTextureExtentForDimension { dimension, size } => {
                write!(f, "extent {size:?} is invalid for {dimension:?} texture")
            }
            Self::TextureMipLevelCountExceedsMaximum {
                mip_level_count,
                maximum,
            } => write!(f, "mip level count {mip_level_count} exceeds maximum {maximum}"),
            Self::MultisampledTextureMultipleMips {
                sample_count,
                mip_level_count,
            } => write!(
                f,
                "multisampled texture ({sample_count} samples) cannot have {mip_level_count} mip levels"
            ),
            Self::InvalidMultisampledTexture {
                sample_count,
                dimension,
                layers,
                usage,
            } => write!(
                f,
                "multisampled texture ({sample_count} samples, {dimension:?}, {layers} layers, {usage:?}) \
                 must be single-layer 2D render attachment without copy or storage usage"
            ),
            Self::FormatUnavailable { format } => write!(f, "texture format {format:?} is unavailable"),
            Self::UnsupportedSampleCount { sample_count } => write!(f, "sample count {sample_count} is unsupported"),
            Self::FormatUnsupportedSampleCount { format, sample_count } => {
                write!(f, "format {format:?} does not support sample count {sample_count}")
            }
            Self::TextureExtentNotBlockAligned {
                format,
                width,
                height,
                block_width,
                block_height,
            } => write!(
                f,
                "texture extent {width}x{height} for {format:?} is not aligned to {block_width}x{block_height} blocks"
            ),
            Self::Compressed3dTextureUnsupported { format } => {
                write!(f, "compressed 3D texture format {format:?} is unsupported")
            }
            Self::InvalidMultiPlanarTexture {
                format,
                dimension,
                size,
                mip_level_count,
                sample_count,
            } => write!(
                f,
                "multi-planar texture {format:?} ({dimension:?}, {size:?}, {mip_level_count} mips, \
                 {sample_count} samples) must be even-sized 2D of one layer, mip and sample without view formats"
            ),
            Self::DuplicateViewFormat { format } => write!(f, "view format {format:?} is duplicated"),
            Self::IncompatibleViewFormat {
                texture_format,
                view_format,
            } => write!(
                f,
                "view format {view_format:?} is not compatible with {texture_format:?}"
            ),
            Self::TransientAttachmentInvalidUsage { usage } => {
                write!(f, "transient attachments may only use RENDER_ATTACHMENT, got {usage:?}")
            }
            Self::TextureExtentExceedsFormatLimit { extent, max_extent } => {
                write!(f, "texture extent {extent:?} exceeds format limit {max_extent:?}")
            }
            Self::TextureLayersExceedFormatLimit { layers, maximum } => {
                write!(f, "texture array layers {layers} exceed format limit {maximum}")
            }
            Self::ZeroFormatResourceSizeLimit { format } => {
                write!(f, "format {format:?} reports a zero resource-size limit")
            }
            Self::TextureResourceSizeExceedsLimit { size, maximum } => {
                write!(f, "texture resource size {size} exceeds limit {maximum}")
            }
            Self::TextureExceedsFramebufferLimits {
                extent,
                layers,
                sample_count,
            } => write!(
                f,
                "texture ({extent:?}, {layers} layers, {sample_count} samples) exceeds framebuffer limits"
            ),
            Self::TextureFormatMissingCopyFootprint { format, aspect } => {
                write!(f, "format {format:?} aspect {aspect:?} has no copy footprint")
            }
            Self::TextureResourceSizeOverflow { format } => {
                write!(f, "texture resource size calculation overflowed for {format:?}")
            }
            Self::TextureViewMipRangeOutOfBounds {
                base_mip_level,
                mip_level_count,
                texture_mip_level_count,
            } => write!(
                f,
                "texture view mip range {base_mip_level}..+{mip_level_count} exceeds {texture_mip_level_count} mips"
            ),
            Self::TextureViewLayerRangeOutOfBounds {
                base_array_layer,
                array_layer_count,
                texture_layers,
            } => write!(
                f,
                "texture view layer range {base_array_layer}..+{array_layer_count} exceeds {texture_layers} layers"
            ),
            Self::MultiPlanarViewRequiresPlaneAspect { format, aspect } => write!(
                f,
                "multi-planar texture {format:?} must be viewed through a plane aspect, got {aspect:?}"
            ),
            Self::MultiPlanarViewFormatMismatch {
                aspect,
                expected,
                actual,
            } => write!(
                f,
                "multi-planar aspect {aspect:?} requires format {expected:?}, got {actual:?}"
            ),
            Self::TextureViewFormatNotDeclared {
                texture_format,
                view_format,
            } => write!(
                f,
                "view format {view_format:?} is not declared by texture format {texture_format:?}"
            ),
            Self::InvalidAspectForFormat { format, aspect } => {
                write!(f, "aspect {aspect:?} is invalid for format {format:?}")
            }
            Self::IncompatibleTextureViewDimension {
                texture_dimension,
                view_dimension,
                base_array_layer,
                array_layer_count,
            } => write!(
                f,
                "view dimension {view_dimension:?} (layers {base_array_layer}..+{array_layer_count}) \
                 is incompatible with {texture_dimension:?} texture"
            ),
            Self::NativeTextureViewCreationRejected { format, dimension } => write!(
                f,
                "backend rejected texture view for format {format:?} and dimension {dimension:?}"
            ),

            // Sampler & query set
            Self::InvalidSamplerLodRange {
                lod_min_clamp,
                lod_max_clamp,
            } => write!(f, "sampler LOD range {lod_min_clamp}..={lod_max_clamp} is invalid"),
            Self::ZeroSamplerAnisotropy => f.write_str("sampler max_anisotropy must be nonzero"),
            Self::SamplerAnisotropyExceedsLimit { requested, limit } => {
                write!(f, "max_anisotropy {requested} exceeds device limit {limit}")
            }
            Self::AnisotropicSamplerRequiresLinearFiltering { max_anisotropy } => write!(
                f,
                "anisotropic sampling ({max_anisotropy}x) requires every filter to be linear"
            ),
            Self::SamplerBorderColorMismatch {
                uses_border_address_mode,
                has_border_color,
            } => write!(
                f,
                "sampler clamp-to-border ({uses_border_address_mode}) disagrees with border color ({has_border_color})"
            ),
            Self::ZeroQueryCount => f.write_str("query count must be nonzero"),
            Self::QueryCountExceedsLimit { count, limit } => {
                write!(f, "query count {count} exceeds limit {limit}")
            }
            Self::QueryStorageSizeOverflow { count } => {
                write!(f, "query storage size overflowed for count {count}")
            }

            // Bind group layout & bind group
            Self::DuplicateBindingNumber { binding } => write!(f, "binding number {binding} is duplicated"),
            Self::EmptyBindingVisibility { binding } => write!(f, "binding {binding} visibility must not be empty"),
            Self::UnknownBindingVisibilityBits { binding, bits } => {
                write!(f, "binding {binding} has unknown visibility bits {bits:#x}")
            }
            Self::BindingArrayMixedWithDynamicBuffer => {
                f.write_str("layout cannot mix binding arrays with dynamic buffer offsets")
            }
            Self::ZeroBindingArrayCount { binding } => write!(f, "binding {binding} array count is zero"),
            Self::BindingArrayWithDynamicOffset { binding } => {
                write!(f, "binding array {binding} cannot use dynamic buffer offsets")
            }
            Self::ZeroMinBindingSize { binding } => {
                write!(f, "binding {binding} minimum buffer binding size is zero")
            }
            Self::StorageTextureUnsupportedAccess {
                binding,
                format,
                access,
            } => write!(
                f,
                "binding {binding} storage texture format {format:?} does not support {access:?}"
            ),
            Self::BindGroupEntryCountMismatch { actual, expected } => {
                write!(f, "bind group has {actual} entries, layout expects {expected}")
            }
            Self::BindGroupEntryAbsentFromLayout { binding } => {
                write!(f, "bind group entry {binding} is absent from its layout")
            }
            Self::BindGroupResourceKindMismatch { binding } => {
                write!(f, "binding {binding} resource kind differs from its layout")
            }
            Self::BindGroupArrayShapeMismatch {
                binding,
                expected_count,
                actual_count,
            } => write!(
                f,
                "binding {binding} array shape {actual_count:?} differs from layout {expected_count:?}"
            ),
            Self::BufferBindingOffsetMisaligned {
                binding,
                offset,
                alignment,
            } => write!(
                f,
                "buffer binding {binding} offset {offset} is not aligned to {alignment}"
            ),
            Self::ZeroBufferBindingSize { binding } => write!(f, "buffer binding {binding} size is zero"),
            Self::BufferBindingRangeOverflow { binding, offset, size } => {
                write!(f, "buffer binding {binding} range {offset}..+{size} overflows")
            }
            Self::BufferBindingRangeOutOfBounds {
                binding,
                offset,
                size,
                buffer_size,
            } => write!(
                f,
                "buffer binding {binding} range {offset}..+{size} exceeds buffer size {buffer_size}"
            ),
            Self::BufferBindingBelowMinimumSize { binding, size, minimum } => write!(
                f,
                "buffer binding {binding} size {size} is smaller than layout minimum {minimum}"
            ),
            Self::StorageBufferBindingSizeMisaligned {
                binding,
                size,
                alignment,
            } => write!(
                f,
                "storage buffer binding {binding} size {size} is not aligned to {alignment}"
            ),
            Self::ComparisonBindingRequiresComparisonSampler { binding } => {
                write!(f, "comparison binding {binding} requires a comparison sampler")
            }
            Self::NonComparisonBindingWithComparisonSampler { binding } => {
                write!(f, "non-comparison binding {binding} cannot use a comparison sampler")
            }
            Self::NonFilteringBindingRequiresNearestSampler { binding } => write!(
                f,
                "non-filtering binding {binding} requires nearest filtering without anisotropy"
            ),
            Self::SampledTextureBindingMismatch {
                binding,
                view_format,
                view_dimension,
                sample_count,
            } => write!(
                f,
                "binding {binding} texture view ({view_format:?}, {view_dimension:?}, {sample_count} samples) \
                 does not match sampled-texture layout"
            ),
            Self::StorageTextureBindingLacksUsage { binding, usage } => write!(
                f,
                "binding {binding} texture lacks STORAGE_BINDING usage (has {usage:?})"
            ),
            Self::StorageTextureBindingMismatch {
                binding,
                expected_format,
                actual_format,
                expected_dimension,
                actual_dimension,
                mip_level_count,
                sample_count,
            } => write!(
                f,
                "binding {binding} storage texture view ({actual_format:?}, {actual_dimension:?}, \
                 {mip_level_count} mips, {sample_count} samples) disagrees with \
                 ({expected_format:?}, {expected_dimension:?})"
            ),
            Self::DynamicBufferBindingMustBeSingular { binding } => {
                write!(f, "dynamic buffer binding {binding} must be singular")
            }
            Self::UnpreparedBindingArray { kind } => write!(f, "{kind} binding array was not prepared"),
            Self::DescriptorPoolSizeOverflow => f.write_str("descriptor pool size overflows u32"),
            Self::ResourceArrayUnsupportedByBackend { binding } => {
                write!(f, "binding {binding} resource array is unsupported by backend")
            }
            Self::SizedBindingExceedsU32 { group, binding, size } => write!(
                f,
                "sized binding {group}:{binding} buffer size {size} exceeds u32 ABI range"
            ),

            // Render & compute pipelines & shader interface
            Self::ZeroVertexBufferStride => f.write_str("vertex buffer stride must be nonzero"),
            Self::VertexBufferStrideMisaligned { stride, alignment } => {
                write!(f, "vertex buffer stride {stride} is not aligned to {alignment}")
            }
            Self::VertexBufferStrideExceedsBackendRange { stride, max } => {
                write!(f, "vertex buffer stride {stride} exceeds backend limit {max}")
            }
            Self::VertexAttributeCountOverflow { total, additional } => {
                write!(f, "vertex attribute count overflow ({total} + {additional})")
            }
            Self::DuplicateVertexAttributeLocation { location } => {
                write!(f, "vertex attribute location {location} is duplicated")
            }
            Self::VertexAttributeLocationExceedsLimit { location, limit } => {
                write!(f, "vertex attribute location {location} exceeds limit {limit}")
            }
            Self::VertexAttributeOffsetMisaligned {
                location,
                offset,
                alignment,
            } => write!(
                f,
                "vertex attribute location {location} offset {offset} is not aligned to {alignment}"
            ),
            Self::VertexAttributeExceedsStride {
                location,
                offset,
                size,
                stride,
            } => write!(
                f,
                "vertex attribute location {location} ({offset}..+{size}) exceeds vertex stride {stride}"
            ),
            Self::VertexBufferSlotsExhausted { limit } => {
                write!(f, "vertex and shader buffers exhaust the {limit} backend slots")
            }
            Self::VertexAttributeFormatUnsupported { format } => {
                write!(f, "vertex attribute format {format:?} is unsupported")
            }
            Self::StripIndexFormatMismatch {
                topology,
                has_strip_index_format,
            } => write!(
                f,
                "topology {topology:?} conflicts with strip_index_format present={has_strip_index_format}"
            ),
            Self::ZeroMultiviewMask => f.write_str("multiview mask must be nonzero"),
            Self::SparseMultiviewMask { mask, expected } => {
                write!(
                    f,
                    "sparse multiview mask {mask:#x} is unsupported; expected {expected:#x}"
                )
            }
            Self::RenderPipelineHasNoAttachments => {
                f.write_str("render pipeline has no color or depth/stencil attachment")
            }
            Self::ColorTargetFormatNotRenderable { format } => {
                write!(f, "color format {format:?} is not color-renderable")
            }
            Self::ColorTargetFormatNotBlendable { format } => {
                write!(f, "color target format {format:?} is not blendable")
            }
            Self::ColorAttachmentByteCostOverflow { total, format } => {
                write!(f, "color attachment byte cost overflowed adding {format:?} to {total}")
            }
            Self::DepthStateWithoutDepthAspect { format } => {
                write!(f, "enabled depth state requires depth aspect, got {format:?}")
            }
            Self::DepthFormatMissingWriteEnabled { format } => {
                write!(f, "depth format {format:?} requires depth_write_enabled")
            }
            Self::DepthCompareRequired { format } => write!(
                f,
                "depth writes or stencil depth-fail operations on {format:?} require depth_compare"
            ),
            Self::StencilStateWithoutStencilAspect { format } => {
                write!(f, "enabled stencil state requires stencil aspect, got {format:?}")
            }
            Self::InvalidDepthStencilFormat { format } => {
                write!(f, "format {format:?} is not a renderable depth/stencil format")
            }
            Self::NonFiniteDepthBias { slope_scale, clamp } => {
                write!(
                    f,
                    "depth bias (slope_scale={slope_scale}, clamp={clamp}) must be finite"
                )
            }
            Self::DepthBiasRequiresTriangleTopology { topology } => {
                write!(f, "depth bias requires a triangle topology, got {topology:?}")
            }
            Self::DepthBiasClampUnsupported => f.write_str("depth bias clamp is unavailable on this device"),
            Self::PartialSampleMaskUnsupported { mask } => {
                write!(f, "sample mask {mask:#x} must select every sample")
            }
            Self::AlphaToCoverageRequiresMultisampling { sample_count } => {
                write!(f, "alpha-to-coverage requires multisampling, got {sample_count} sample")
            }
            Self::AlphaToCoverageRequiresVec4F32Output => {
                f.write_str("alpha-to-coverage requires a vec4<f32> fragment output at location 0")
            }
            Self::MinMaxBlendRequiresOneFactors => {
                f.write_str("min/max blend operations require One source and destination factors")
            }
            Self::IndependentBlendUnavailable => {
                f.write_str("independent blend is unavailable and color target states differ")
            }
            Self::ComputeWorkgroupSizeOverflow { workgroup_size } => {
                write!(f, "compute workgroup size {workgroup_size:?} overflows u32")
            }
            Self::ShaderEntryPointAbsentFromAbi { entry_point } => {
                write!(f, "shader entry point {entry_point:?} is absent from artifact ABI")
            }
            Self::ShaderEntryPointStageMismatch {
                entry_point,
                actual,
                expected,
            } => write!(
                f,
                "shader entry point {entry_point:?} is {actual:?}, expected {expected:?}"
            ),
            Self::DuplicatePipelineConstant { id } => write!(f, "pipeline constant ID {id} is duplicated"),
            Self::PipelineConstantAbsentFromAbi { id } => {
                write!(f, "pipeline constant ID {id} is absent from artifact ABI")
            }
            Self::PipelineConstantTypeMismatch { id, actual, expected } => {
                write!(f, "pipeline constant ID {id} is {actual:?}, expected {expected:?}")
            }
            Self::BakedPipelineConstantValueMismatch { id } => {
                write!(f, "pipeline constant ID {id} differs from its baked value")
            }
            Self::MissingBakedPipelineConstant { id } => {
                write!(f, "artifact requires baked pipeline constant ID {id}")
            }
            Self::ImmediateDataSizeMisaligned { size, alignment } => {
                write!(f, "immediate-data size {size} is not aligned to {alignment} bytes")
            }
            Self::IncompatibleStageImmediateDataSizes { first, second } => write!(
                f,
                "selected shader stages require incompatible immediate-data sizes ({first} vs {second})"
            ),
            Self::ImmediateDataSizeMismatch { actual, expected } => {
                write!(f, "immediate-data size is {actual}, expected {expected}")
            }
            Self::ShaderStagesDisagreeOnBinding { group, binding } => {
                write!(f, "shader stages disagree about binding {group}:{binding}")
            }
            Self::PipelineBindGroupCountTooSmall { actual, required } => {
                write!(f, "pipeline has {actual} bind groups, shader ABI references {required}")
            }
            Self::ShaderBindingAbsentFromLayout { group, binding } => {
                write!(f, "shader binding {group}:{binding} is absent from pipeline layout")
            }
            Self::ShaderBindingVisibilityMismatch {
                group,
                binding,
                actual,
                required,
            } => write!(
                f,
                "binding {group}:{binding} visibility {actual:?} does not include {required:?}"
            ),
            Self::ShaderBindingArrayCountMismatch {
                group,
                binding,
                layout_count,
                shader_array,
            } => write!(
                f,
                "binding {group}:{binding} layout count {layout_count:?} disagrees with shader {shader_array:?}"
            ),
            Self::ShaderBindingTypeMismatch { group, binding } => {
                write!(f, "binding {group}:{binding} type does not match shader ABI")
            }
            Self::ShaderBindingMinimumSizeTooSmall {
                group,
                binding,
                layout_minimum,
                shader_minimum,
            } => write!(
                f,
                "binding {group}:{binding} layout minimum {layout_minimum} is below shader requirement {shader_minimum}"
            ),
            Self::FilteringSamplerPairedWithUnfilterableTexture {
                sampler_group,
                sampler_binding,
                texture_group,
                texture_binding,
            } => write!(
                f,
                "filtering sampler {sampler_group}:{sampler_binding} is paired with \
                 unfilterable texture {texture_group}:{texture_binding}"
            ),
            Self::PointListRequiresPointSizeOutput => {
                f.write_str("point-list pipelines require the vertex entry point to write PointSize")
            }
            Self::FragmentInputMissingVertexOutput { location } => {
                write!(f, "fragment input location {location} is absent from vertex outputs")
            }
            Self::FragmentInputIncompatibleWithVertexOutput { location } => {
                write!(
                    f,
                    "fragment input location {location} is incompatible with vertex output"
                )
            }
            Self::FragDepthOutputRequiresDepthAttachment => {
                f.write_str("fragment entry point writing FragDepth requires a depth attachment")
            }
            Self::VertexInputMissingAttribute { location } => {
                write!(f, "vertex input location {location} has no vertex attribute")
            }
            Self::VertexAttributeIncompatibleScalarType { location, format } => write!(
                f,
                "vertex attribute location {location} format {format:?} has incompatible scalar type"
            ),
            Self::FragmentOutputIncompatibleWithColorTarget { location, format } => write!(
                f,
                "fragment output location {location} is incompatible with color format {format:?}"
            ),
            Self::DualSourceBlendingMismatch {
                target_count,
                shader_dual_source,
            } => write!(
                f,
                "dual-source blending requires one color target (got {target_count}) \
                 and dual-source shader output ({shader_dual_source})"
            ),

            // Render pass attachments
            Self::RenderPassHasNoAttachments => f.write_str("render pass has no attachments"),
            Self::AttachmentViewNotSingleMip {
                attachment,
                mip_level_count,
            } => write!(
                f,
                "{attachment} must select exactly one mip level, got {mip_level_count}"
            ),
            Self::AttachmentViewInvalidDimension { attachment, dimension } => {
                write!(f, "{attachment} must use a 2D or 2D-array view, got {dimension:?}")
            }
            Self::DepthStencilAttachmentHasNoOps => f.write_str("depth/stencil attachment has no operations"),
            Self::DepthStencilOpsTargetAbsentAspect { format, aspect } => write!(
                f,
                "depth/stencil operations target an aspect absent from ({format:?}, {aspect:?})"
            ),
            Self::InvalidDepthClearValue { value } => {
                write!(f, "depth clear value {value} must be finite and in 0.0..=1.0")
            }
            Self::IncompatibleResolveAttachment {
                source_format,
                destination_format,
                source_samples,
                destination_samples,
            } => write!(
                f,
                "resolve source ({source_format:?}, {source_samples} samples) is incompatible \
                 with target ({destination_format:?}, {destination_samples} samples)"
            ),
            Self::RenderAttachmentGeometryMismatch {
                expected_extent,
                actual_extent,
                expected_samples,
                actual_samples,
                expected_layers,
                actual_layers,
            } => write!(
                f,
                "render attachment ({actual_extent:?}, {actual_samples} samples, {actual_layers} layers) \
                 differs from ({expected_extent:?}, {expected_samples} samples, {expected_layers} layers)"
            ),
            Self::OverlappingRenderAttachments { mip_level, array_layer } => write!(
                f,
                "render attachment subresources overlap at mip {mip_level}, layer {array_layer}"
            ),
            Self::ArrayAttachmentRequiresMultiview { layers } => {
                write!(f, "array-layer render attachment ({layers} layers) requires multiview")
            }
            Self::InvalidMultiviewLayerCount { layers } => {
                write!(f, "render attachment layer count {layers} is invalid for multiview")
            }
            Self::InvalidMultiviewMaskForLayers {
                mask,
                expected,
                layers,
                max_views,
            } => write!(
                f,
                "multiview mask {mask:#x} (expected {expected:#x}) for {layers} layers exceeds limit {max_views}"
            ),
            Self::NonFiniteColorClear => f.write_str("color clear values must be finite"),

            // Transfer, copy & query resolve
            Self::BufferRowStrideNotBlockAligned {
                bytes_per_row,
                block_bytes,
            } => write!(
                f,
                "buffer row stride {bytes_per_row} is not a multiple of block size {block_bytes}"
            ),
            Self::TransferLayoutArithmeticOverflow { field } => {
                write!(f, "transfer layout {field} arithmetic overflowed")
            }
            Self::TransferLayoutExceedsRange { field, value } => {
                write!(f, "transfer layout {field} ({value}) exceeds supported range")
            }
            Self::QueryResolveOffsetMisaligned { offset, alignment } => {
                write!(f, "query resolve offset {offset} is not aligned to {alignment}")
            }
            Self::QueryResolveDestinationOutOfBounds {
                offset,
                size,
                buffer_size,
            } => write!(
                f,
                "query resolve range {offset}..+{size} exceeds destination buffer size {buffer_size}"
            ),
            Self::QueryResolveMissingUsage { usage } => {
                write!(f, "query resolve destination lacks QUERY_RESOLVE usage (has {usage:?})")
            }

            // Submission, readback & timestamps
            Self::QuerySetNotTimestamps { actual } => {
                write!(f, "query set must contain timestamps, got {actual:?}")
            }
            Self::QueryRangeOutOfBounds { start, end, count } => {
                write!(
                    f,
                    "query range {start}..{end} is empty or exceeds query set count {count}"
                )
            }
            Self::SubmissionNotSubmitted { requested, latest } => write!(
                f,
                "submission {} has not been submitted (latest: {:?})",
                requested.value(),
                latest.map(crate::SubmissionId::value)
            ),
            Self::PendingTimestampReadbackConflict => {
                f.write_str("query set already has a different pending timestamp readback")
            }
            Self::TimestampSlotRewrittenAfterSubmission {
                slot,
                written_at,
                requested_after,
            } => write!(
                f,
                "timestamp slot {slot} was rewritten at submission {} after requested {}",
                written_at.value(),
                requested_after.value()
            ),
            Self::TimestampSlotNotSubmitted { slot } => {
                write!(f, "timestamp slot {slot} has not been submitted")
            }
            Self::ReadbackBufferDestroyedWhileReserved => f.write_str("cannot destroy a buffer reserved for readback"),
            Self::BufferReadbackRangeEmptyOrReversed { start, end } => {
                write!(f, "buffer readback range {start}..{end} is empty or reversed")
            }
            Self::BufferReadbackRangeMisaligned {
                start,
                end,
                start_alignment,
                end_alignment,
            } => write!(
                f,
                "buffer readback range {start}..{end} does not satisfy alignments ({start_alignment}, {end_alignment})"
            ),
            Self::BufferReadbackRangeExceedsBuffer { end, buffer_size } => {
                write!(f, "buffer readback end {end} exceeds buffer size {buffer_size}")
            }
            Self::BufferAlreadyHasActiveReadback => f.write_str("buffer already has an active readback"),

            // Surface & presentation
            Self::RawWindowHandleNotSupported { kind } => {
                write!(f, "raw {kind} handle is not supported by raw-window-handle")
            }
            Self::RawWindowHandleUnavailable { kind } => {
                write!(f, "raw {kind} handle is unavailable")
            }
            Self::NullNativeDisplayHandle { platform } => {
                write!(f, "{platform} display handle is null")
            }
            Self::UnsupportedWindowHandle { backend } => {
                write!(f, "window handle is unsupported by {backend}")
            }
            Self::SurfacePresentationUnsupported => f.write_str("selected device cannot present to this surface"),
            Self::ZeroSurfaceExtent { width, height } => {
                write!(f, "surface extent {width}x{height} must be nonzero")
            }
            Self::EmptySurfaceUsage => f.write_str("surface usage must be nonzero"),
            Self::ZeroSurfaceFrameLatency => f.write_str("desired maximum frame latency must be nonzero"),
            Self::SurfaceFrameLatencyOutOfRange { requested, min, max } => {
                write!(f, "desired maximum frame latency {requested} is outside {min}..={max}")
            }
            Self::SurfaceFormatNotColor { format } => {
                write!(f, "surface format {format:?} is not a color format")
            }
            Self::SurfaceFormatUnsupported { format } => {
                write!(f, "surface format {format:?} is not supported")
            }
            Self::SurfacePresentModeUnsupported { mode } => {
                write!(f, "present mode {mode:?} is not supported by surface")
            }
            Self::SurfaceAlphaModeUnsupported { mode } => {
                write!(f, "alpha mode {mode:?} is not supported by surface")
            }
            Self::SurfaceUsageUnsupported { usage } => {
                write!(f, "surface usage {usage:?} is not supported")
            }
            Self::SurfaceHasAcquiredFrame => f.write_str("surface already has an acquired frame"),
            Self::SurfaceNotConfigured => f.write_str("surface must be configured before frame acquisition"),
            Self::SurfaceFrameIdentityMismatch => {
                f.write_str("surface, token, and texture do not identify the same frame")
            }
            Self::SurfaceFrameTextureOwnershipMismatch => {
                f.write_str("transient surface texture does not belong to this frame")
            }
            Self::SurfaceFrameTextureCannotBeDestroyed => {
                f.write_str("surface-frame textures are consumed only by present or discard")
            }
            Self::DuplicateSurfaceFramePresentation => {
                f.write_str("surface frame was scheduled for presentation more than once")
            }
            Self::SurfaceFramePresentationAlreadyScheduled => {
                f.write_str("surface frame presentation was already scheduled")
            }

            // Shared textures
            Self::SharedTextureMustBe2d { dimension } => {
                write!(f, "shared texture must be 2D, got {dimension:?}")
            }
            Self::SharedTextureMustBeSingleLayer { layers } => {
                write!(f, "shared texture must have 1 layer, got {layers}")
            }
            Self::SharedTextureMustBeSingleMip { mip_level_count } => {
                write!(f, "shared texture must have 1 mip level, got {mip_level_count}")
            }
            Self::SharedTextureMustBeSingleSample { sample_count } => {
                write!(f, "shared texture must have 1 sample, got {sample_count}")
            }
            Self::SharedTextureFormatUnsupported { format } => {
                write!(
                    f,
                    "shared texture must have an uncompressed color format, got {format:?}"
                )
            }
            Self::SharedTextureViewFormatsNotAllowed => {
                f.write_str("shared texture cannot declare alternate view formats")
            }
            Self::SharedTextureCannotBeTransient => f.write_str("shared texture cannot be a transient attachment"),
            Self::SharedMemoryLayoutNotFromBackend { backend } => {
                write!(f, "shared memory layout was not exported by a {backend} device")
            }
            Self::SharedTextureDescriptorMismatch => {
                f.write_str("descriptor differs from the one the shared memory was exported with")
            }
            Self::SharedTextureNoCompatibleMemoryType => f.write_str("no memory type can hold the shared image"),
            Self::SharedMemoryHandleWrongKind { expected } => {
                write!(f, "shared texture import requires a {expected} handle")
            }
            Self::SharedMemoryAllocationIncompatible {
                required_size,
                exported_size,
            } => write!(
                f,
                "exported shared memory ({exported_size}B) cannot hold image requiring {required_size}B"
            ),
            Self::SharedMemoryMachPortMissingIoSurface => f.write_str("Mach port names no IOSurface"),
            Self::SharedTextureExtentMismatch { expected, actual } => write!(
                f,
                "shared surface extent {actual:?} differs from descriptor extent {expected:?}"
            ),
        }
    }
}

impl Error for DescriptorValidationError {}
