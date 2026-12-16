use std::fmt;

use super::super::DescriptorValidationError;

impl DescriptorValidationError {
    /// Render pipeline state messages.
    pub(super) fn fmt_render_pipeline_state(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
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
            _ => unreachable!("fmt_render_pipeline_state received a variant outside its group"),
        }
    }

    /// Shader interface, pipeline constant and binding agreement messages.
    pub(super) fn fmt_shader_interface(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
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
            _ => unreachable!("fmt_shader_interface received a variant outside its group"),
        }
    }

    /// Render pass attachment messages.
    pub(super) fn fmt_render_pass(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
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
            _ => unreachable!("fmt_render_pass received a variant outside its group"),
        }
    }
}
