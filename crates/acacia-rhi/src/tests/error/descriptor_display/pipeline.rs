use crate::{
    DescriptorValidationError, PipelineConstantType, PrimitiveTopology, ShaderBindingArray, ShaderStage, ShaderStages,
    TextureFormat, VertexFormat,
};

use super::{assert_message, entry_point};

#[test]
fn pipeline_messages() {
    let format = TextureFormat::Rgba8Unorm;
    let vertex_format = VertexFormat::Uint8x2;
    assert_message(
        DescriptorValidationError::ZeroVertexBufferStride,
        "vertex buffer stride must be nonzero",
    );
    assert_message(
        DescriptorValidationError::VertexBufferStrideMisaligned {
            stride: 6,
            alignment: 4,
        },
        "vertex buffer stride 6 is not aligned to 4",
    );
    assert_message(
        DescriptorValidationError::VertexBufferStrideExceedsBackendRange { stride: 8, max: 4 },
        "vertex buffer stride 8 exceeds backend limit 4",
    );
    assert_message(
        DescriptorValidationError::VertexAttributeCountOverflow {
            total: 3,
            additional: 2,
        },
        "vertex attribute count overflow (3 + 2)",
    );
    assert_message(
        DescriptorValidationError::DuplicateVertexAttributeLocation { location: 1 },
        "vertex attribute location 1 is duplicated",
    );
    assert_message(
        DescriptorValidationError::VertexAttributeLocationExceedsLimit { location: 5, limit: 4 },
        "vertex attribute location 5 exceeds limit 4",
    );
    assert_message(
        DescriptorValidationError::VertexAttributeOffsetMisaligned {
            location: 1,
            offset: 2,
            alignment: 4,
        },
        "vertex attribute location 1 offset 2 is not aligned to 4",
    );
    assert_message(
        DescriptorValidationError::VertexAttributeExceedsStride {
            location: 1,
            offset: 4,
            size: 8,
            stride: 8,
        },
        "vertex attribute location 1 (4..+8) exceeds vertex stride 8",
    );
    assert_message(
        DescriptorValidationError::VertexBufferSlotsExhausted { limit: 8 },
        "vertex and shader buffers exhaust the 8 backend slots",
    );
    assert_message(
        DescriptorValidationError::VertexAttributeFormatUnsupported { format: vertex_format },
        &format!("vertex attribute format {vertex_format:?} is unsupported"),
    );
    assert_message(
        DescriptorValidationError::StripIndexFormatMismatch {
            topology: PrimitiveTopology::TriangleList,
            has_strip_index_format: true,
        },
        &format!(
            "topology {:?} conflicts with strip_index_format present=true",
            PrimitiveTopology::TriangleList
        ),
    );
    assert_message(
        DescriptorValidationError::ZeroMultiviewMask,
        "multiview mask must be nonzero",
    );
    assert_message(
        DescriptorValidationError::SparseMultiviewMask {
            mask: 0x5,
            expected: 0x3,
        },
        "sparse multiview mask 0x5 is unsupported; expected 0x3",
    );
    assert_message(
        DescriptorValidationError::RenderPipelineHasNoAttachments,
        "render pipeline has no color or depth/stencil attachment",
    );
    assert_message(
        DescriptorValidationError::ColorTargetFormatNotRenderable { format },
        &format!("color format {format:?} is not color-renderable"),
    );
    assert_message(
        DescriptorValidationError::ColorTargetFormatNotBlendable { format },
        &format!("color target format {format:?} is not blendable"),
    );
    assert_message(
        DescriptorValidationError::ColorAttachmentByteCostOverflow { total: 10, format },
        &format!("color attachment byte cost overflowed adding {format:?} to 10"),
    );
    assert_message(
        DescriptorValidationError::DepthStateWithoutDepthAspect { format },
        &format!("enabled depth state requires depth aspect, got {format:?}"),
    );
    assert_message(
        DescriptorValidationError::DepthFormatMissingWriteEnabled { format },
        &format!("depth format {format:?} requires depth_write_enabled"),
    );
    assert_message(
        DescriptorValidationError::DepthCompareRequired { format },
        &format!("depth writes or stencil depth-fail operations on {format:?} require depth_compare"),
    );
    assert_message(
        DescriptorValidationError::StencilStateWithoutStencilAspect { format },
        &format!("enabled stencil state requires stencil aspect, got {format:?}"),
    );
    assert_message(
        DescriptorValidationError::InvalidDepthStencilFormat { format },
        &format!("format {format:?} is not a renderable depth/stencil format"),
    );
    assert_message(
        DescriptorValidationError::NonFiniteDepthBias {
            slope_scale: f32::NAN,
            clamp: 0.0,
        },
        "depth bias (slope_scale=NaN, clamp=0) must be finite",
    );
    assert_message(
        DescriptorValidationError::DepthBiasRequiresTriangleTopology {
            topology: PrimitiveTopology::PointList,
        },
        &format!(
            "depth bias requires a triangle topology, got {:?}",
            PrimitiveTopology::PointList
        ),
    );
    assert_message(
        DescriptorValidationError::DepthBiasClampUnsupported,
        "depth bias clamp is unavailable on this device",
    );
    assert_message(
        DescriptorValidationError::PartialSampleMaskUnsupported { mask: 0x2 },
        "sample mask 0x2 must select every sample",
    );
    assert_message(
        DescriptorValidationError::AlphaToCoverageRequiresMultisampling { sample_count: 1 },
        "alpha-to-coverage requires multisampling, got 1 sample",
    );
    assert_message(
        DescriptorValidationError::AlphaToCoverageRequiresVec4F32Output,
        "alpha-to-coverage requires a vec4<f32> fragment output at location 0",
    );
    assert_message(
        DescriptorValidationError::MinMaxBlendRequiresOneFactors,
        "min/max blend operations require One source and destination factors",
    );
    assert_message(
        DescriptorValidationError::IndependentBlendUnavailable,
        "independent blend is unavailable and color target states differ",
    );
    assert_message(
        DescriptorValidationError::ComputeWorkgroupSizeOverflow {
            workgroup_size: [1, 2, 3],
        },
        "compute workgroup size [1, 2, 3] overflows u32",
    );
    assert_message(
        DescriptorValidationError::ShaderEntryPointAbsentFromAbi {
            entry_point: entry_point(),
        },
        &format!("shader entry point {:?} is absent from artifact ABI", entry_point()),
    );
    assert_message(
        DescriptorValidationError::ShaderEntryPointStageMismatch {
            entry_point: entry_point(),
            actual: ShaderStage::Vertex,
            expected: ShaderStage::Fragment,
        },
        &format!("shader entry point {:?} is Vertex, expected Fragment", entry_point()),
    );
    assert_message(
        DescriptorValidationError::DuplicatePipelineConstant { id: 3 },
        "pipeline constant ID 3 is duplicated",
    );
    assert_message(
        DescriptorValidationError::PipelineConstantAbsentFromAbi { id: 3 },
        "pipeline constant ID 3 is absent from artifact ABI",
    );
    assert_message(
        DescriptorValidationError::PipelineConstantTypeMismatch {
            id: 3,
            actual: PipelineConstantType::Bool,
            expected: PipelineConstantType::F32,
        },
        "pipeline constant ID 3 is Bool, expected F32",
    );
    assert_message(
        DescriptorValidationError::BakedPipelineConstantValueMismatch { id: 3 },
        "pipeline constant ID 3 differs from its baked value",
    );
    assert_message(
        DescriptorValidationError::MissingBakedPipelineConstant { id: 3 },
        "artifact requires baked pipeline constant ID 3",
    );
    assert_message(
        DescriptorValidationError::ImmediateDataSizeMisaligned { size: 6, alignment: 4 },
        "immediate-data size 6 is not aligned to 4 bytes",
    );
    assert_message(
        DescriptorValidationError::IncompatibleStageImmediateDataSizes { first: 4, second: 8 },
        "selected shader stages require incompatible immediate-data sizes (4 vs 8)",
    );
    assert_message(
        DescriptorValidationError::ImmediateDataSizeMismatch { actual: 4, expected: 8 },
        "immediate-data size is 4, expected 8",
    );
    assert_message(
        DescriptorValidationError::ShaderStagesDisagreeOnBinding { group: 1, binding: 2 },
        "shader stages disagree about binding 1:2",
    );
    assert_message(
        DescriptorValidationError::PipelineBindGroupCountTooSmall { actual: 1, required: 2 },
        "pipeline has 1 bind groups, shader ABI references 2",
    );
    assert_message(
        DescriptorValidationError::ShaderBindingAbsentFromLayout { group: 1, binding: 2 },
        "shader binding 1:2 is absent from pipeline layout",
    );
    let actual = ShaderStages::VERTEX;
    let required = ShaderStages::FRAGMENT;
    assert_message(
        DescriptorValidationError::ShaderBindingVisibilityMismatch {
            group: 1,
            binding: 2,
            actual,
            required,
        },
        &format!("binding 1:2 visibility {actual:?} does not include {required:?}"),
    );
    assert_message(
        DescriptorValidationError::ShaderBindingArrayCountMismatch {
            group: 1,
            binding: 2,
            layout_count: Some(2),
            shader_array: ShaderBindingArray::Runtime,
        },
        "binding 1:2 layout count Some(2) disagrees with shader Runtime",
    );
    assert_message(
        DescriptorValidationError::ShaderBindingTypeMismatch { group: 1, binding: 2 },
        "binding 1:2 type does not match shader ABI",
    );
    assert_message(
        DescriptorValidationError::ShaderBindingMinimumSizeTooSmall {
            group: 1,
            binding: 2,
            layout_minimum: 4,
            shader_minimum: 8,
        },
        "binding 1:2 layout minimum 4 is below shader requirement 8",
    );
    assert_message(
        DescriptorValidationError::FilteringSamplerPairedWithUnfilterableTexture {
            sampler_group: 0,
            sampler_binding: 1,
            texture_group: 0,
            texture_binding: 2,
        },
        "filtering sampler 0:1 is paired with unfilterable texture 0:2",
    );
    assert_message(
        DescriptorValidationError::PointListRequiresPointSizeOutput,
        "point-list pipelines require the vertex entry point to write PointSize",
    );
    assert_message(
        DescriptorValidationError::FragmentInputMissingVertexOutput { location: 2 },
        "fragment input location 2 is absent from vertex outputs",
    );
    assert_message(
        DescriptorValidationError::FragmentInputIncompatibleWithVertexOutput { location: 2 },
        "fragment input location 2 is incompatible with vertex output",
    );
    assert_message(
        DescriptorValidationError::FragDepthOutputRequiresDepthAttachment,
        "fragment entry point writing FragDepth requires a depth attachment",
    );
    assert_message(
        DescriptorValidationError::VertexInputMissingAttribute { location: 2 },
        "vertex input location 2 has no vertex attribute",
    );
    assert_message(
        DescriptorValidationError::VertexAttributeIncompatibleScalarType {
            location: 2,
            format: vertex_format,
        },
        &format!("vertex attribute location 2 format {vertex_format:?} has incompatible scalar type"),
    );
    assert_message(
        DescriptorValidationError::FragmentOutputIncompatibleWithColorTarget { location: 2, format },
        &format!("fragment output location 2 is incompatible with color format {format:?}"),
    );
    assert_message(
        DescriptorValidationError::DualSourceBlendingMismatch {
            target_count: 2,
            shader_dual_source: true,
        },
        "dual-source blending requires one color target (got 2) and dual-source shader output (true)",
    );
}
