use crate::{
    BufferUsages, CompositeAlphaMode, DescriptorValidationError, Extent3d, MemoryIntent, PipelineConstantType,
    PresentMode, PrimitiveTopology, QueryType, ShaderBindingArray, ShaderEntryPointId, ShaderStage, ShaderStages,
    StorageTextureAccess, SubmissionId, TextureAspect, TextureDimension, TextureFormat, TextureUsages,
    TextureViewDimension, VertexFormat,
};

fn assert_message(error: DescriptorValidationError, expected: &str) {
    assert_eq!(error.to_string(), expected);
}

fn extent() -> Extent3d {
    Extent3d {
        width: 5,
        height: 6,
        depth_or_array_layers: 2,
    }
}

fn entry_point() -> ShaderEntryPointId {
    ShaderEntryPointId::new(1, 2).unwrap()
}

#[test]
fn buffer_and_memory_messages() {
    assert_message(DescriptorValidationError::ZeroBufferSize, "buffer size must be nonzero");
    assert_message(
        DescriptorValidationError::EmptyBufferUsage,
        "buffer usage must be nonzero",
    );
    assert_message(
        DescriptorValidationError::TransientMemoryOnBuffer,
        "transient attachment memory is only valid for textures",
    );
    assert_message(
        DescriptorValidationError::MapReadInvalidUsageCombination {
            usage: BufferUsages::COPY_SRC,
        },
        &format!(
            "MAP_READ may only be combined with COPY_DST, got {:?}",
            BufferUsages::COPY_SRC
        ),
    );
    assert_message(
        DescriptorValidationError::MapReadRequiresCpuReadback {
            memory: MemoryIntent::GpuOnly,
        },
        "MAP_READ requires CpuReadback memory intent, got GpuOnly",
    );
    assert_message(
        DescriptorValidationError::ZeroStagingBufferSize,
        "staging buffer size must be nonzero",
    );
    assert_message(
        DescriptorValidationError::StagingNotReserved,
        "buffer write was recorded without reserved staging",
    );
    assert_message(
        DescriptorValidationError::BufferWriteOutOfBounds {
            offset: 4,
            length: 8,
            buffer_size: 10,
        },
        "buffer write at offset 4 of length 8 exceeds buffer size 10",
    );
    assert_message(
        DescriptorValidationError::AllocationNotHostVisible,
        "cannot map memory that is not host-visible",
    );
    assert_message(
        DescriptorValidationError::MappedAllocationRangeOutOfBounds {
            offset: 4,
            length: 8,
            allocation_size: 10,
        },
        "mapped range 4..+8 exceeds allocation size 10",
    );
}

#[test]
fn texture_messages() {
    let size = extent();
    let format = TextureFormat::Rgba8Unorm;
    assert_message(
        DescriptorValidationError::ZeroTextureExtent { size },
        &format!("texture extent {size:?} must be nonzero"),
    );
    assert_message(
        DescriptorValidationError::ZeroTextureMipLevelCount,
        "texture mip level count must be nonzero",
    );
    assert_message(
        DescriptorValidationError::ZeroTextureSampleCount,
        "texture sample count must be nonzero",
    );
    assert_message(
        DescriptorValidationError::EmptyTextureUsage,
        "texture usage must be nonzero",
    );
    assert_message(
        DescriptorValidationError::InvalidTextureExtentForDimension {
            dimension: TextureDimension::D3,
            size,
        },
        &format!("extent {size:?} is invalid for {:?} texture", TextureDimension::D3),
    );
    assert_message(
        DescriptorValidationError::TextureMipLevelCountExceedsMaximum {
            mip_level_count: 4,
            maximum: 3,
        },
        "mip level count 4 exceeds maximum 3",
    );
    assert_message(
        DescriptorValidationError::MultisampledTextureMultipleMips {
            sample_count: 4,
            mip_level_count: 2,
        },
        "multisampled texture (4 samples) cannot have 2 mip levels",
    );
    let usage = TextureUsages::COPY_SRC;
    assert_message(
        DescriptorValidationError::InvalidMultisampledTexture {
            sample_count: 4,
            dimension: TextureDimension::D3,
            layers: 2,
            usage,
        },
        &format!(
            "multisampled texture (4 samples, {:?}, 2 layers, {usage:?}) must be single-layer 2D render attachment without copy or storage usage",
            TextureDimension::D3
        ),
    );
    assert_message(
        DescriptorValidationError::FormatUnavailable { format },
        &format!("texture format {format:?} is unavailable"),
    );
    assert_message(
        DescriptorValidationError::UnsupportedSampleCount { sample_count: 3 },
        "sample count 3 is unsupported",
    );
    assert_message(
        DescriptorValidationError::FormatUnsupportedSampleCount {
            format,
            sample_count: 3,
        },
        &format!("format {format:?} does not support sample count 3"),
    );
    assert_message(
        DescriptorValidationError::TextureExtentNotBlockAligned {
            format,
            width: 5,
            height: 6,
            block_width: 4,
            block_height: 4,
        },
        &format!("texture extent 5x6 for {format:?} is not aligned to 4x4 blocks"),
    );
    assert_message(
        DescriptorValidationError::Compressed3dTextureUnsupported { format },
        &format!("compressed 3D texture format {format:?} is unsupported"),
    );
    assert_message(
        DescriptorValidationError::InvalidMultiPlanarTexture {
            format,
            dimension: TextureDimension::D2,
            size,
            mip_level_count: 2,
            sample_count: 1,
        },
        &format!(
            "multi-planar texture {format:?} ({:?}, {size:?}, 2 mips, 1 samples) must be even-sized 2D of one layer, mip and sample without view formats",
            TextureDimension::D2
        ),
    );
    assert_message(
        DescriptorValidationError::DuplicateViewFormat { format },
        &format!("view format {format:?} is duplicated"),
    );
    assert_message(
        DescriptorValidationError::IncompatibleViewFormat {
            texture_format: format,
            view_format: TextureFormat::Bgra8Unorm,
        },
        &format!(
            "view format {:?} is not compatible with {format:?}",
            TextureFormat::Bgra8Unorm
        ),
    );
    assert_message(
        DescriptorValidationError::TransientAttachmentInvalidUsage { usage },
        &format!("transient attachments may only use RENDER_ATTACHMENT, got {usage:?}"),
    );
    assert_message(
        DescriptorValidationError::TextureExtentExceedsFormatLimit {
            extent: size,
            max_extent: extent(),
        },
        &format!("texture extent {size:?} exceeds format limit {:?}", extent()),
    );
    assert_message(
        DescriptorValidationError::TextureLayersExceedFormatLimit { layers: 5, maximum: 4 },
        "texture array layers 5 exceed format limit 4",
    );
    assert_message(
        DescriptorValidationError::ZeroFormatResourceSizeLimit { format },
        &format!("format {format:?} reports a zero resource-size limit"),
    );
    assert_message(
        DescriptorValidationError::TextureResourceSizeExceedsLimit { size: 10, maximum: 8 },
        "texture resource size 10 exceeds limit 8",
    );
    assert_message(
        DescriptorValidationError::TextureExceedsFramebufferLimits {
            extent: size,
            layers: 2,
            sample_count: 4,
        },
        &format!("texture ({size:?}, 2 layers, 4 samples) exceeds framebuffer limits"),
    );
    assert_message(
        DescriptorValidationError::TextureFormatMissingCopyFootprint {
            format,
            aspect: TextureAspect::All,
        },
        &format!(
            "format {format:?} aspect {:?} has no copy footprint",
            TextureAspect::All
        ),
    );
    assert_message(
        DescriptorValidationError::TextureResourceSizeOverflow { format },
        &format!("texture resource size calculation overflowed for {format:?}"),
    );
    assert_message(
        DescriptorValidationError::TextureViewMipRangeOutOfBounds {
            base_mip_level: 1,
            mip_level_count: 3,
            texture_mip_level_count: 2,
        },
        "texture view mip range 1..+3 exceeds 2 mips",
    );
    assert_message(
        DescriptorValidationError::TextureViewLayerRangeOutOfBounds {
            base_array_layer: 1,
            array_layer_count: 3,
            texture_layers: 2,
        },
        "texture view layer range 1..+3 exceeds 2 layers",
    );
    assert_message(
        DescriptorValidationError::MultiPlanarViewRequiresPlaneAspect {
            format,
            aspect: TextureAspect::All,
        },
        &format!(
            "multi-planar texture {format:?} must be viewed through a plane aspect, got {:?}",
            TextureAspect::All
        ),
    );
    assert_message(
        DescriptorValidationError::MultiPlanarViewFormatMismatch {
            aspect: TextureAspect::Plane0,
            expected: format,
            actual: TextureFormat::Bgra8Unorm,
        },
        &format!(
            "multi-planar aspect {:?} requires format {format:?}, got {:?}",
            TextureAspect::Plane0,
            TextureFormat::Bgra8Unorm
        ),
    );
    assert_message(
        DescriptorValidationError::TextureViewFormatNotDeclared {
            texture_format: format,
            view_format: TextureFormat::Bgra8Unorm,
        },
        &format!(
            "view format {:?} is not declared by texture format {format:?}",
            TextureFormat::Bgra8Unorm
        ),
    );
    assert_message(
        DescriptorValidationError::InvalidAspectForFormat {
            format,
            aspect: TextureAspect::DepthOnly,
        },
        &format!("aspect {:?} is invalid for format {format:?}", TextureAspect::DepthOnly),
    );
    assert_message(
        DescriptorValidationError::IncompatibleTextureViewDimension {
            texture_dimension: TextureDimension::D2,
            view_dimension: TextureViewDimension::D3,
            base_array_layer: 1,
            array_layer_count: 2,
        },
        &format!(
            "view dimension {:?} (layers 1..+2) is incompatible with {:?} texture",
            TextureViewDimension::D3,
            TextureDimension::D2
        ),
    );
    assert_message(
        DescriptorValidationError::NativeTextureViewCreationRejected {
            format,
            dimension: TextureViewDimension::Cube,
        },
        &format!(
            "backend rejected texture view for format {format:?} and dimension {:?}",
            TextureViewDimension::Cube
        ),
    );
}

#[test]
fn sampler_and_query_messages() {
    assert_message(
        DescriptorValidationError::InvalidSamplerLodRange {
            lod_min_clamp: 2.0,
            lod_max_clamp: 1.0,
        },
        "sampler LOD range 2..=1 is invalid",
    );
    assert_message(
        DescriptorValidationError::ZeroSamplerAnisotropy,
        "sampler max_anisotropy must be nonzero",
    );
    assert_message(
        DescriptorValidationError::SamplerAnisotropyExceedsLimit {
            requested: 16,
            limit: 8.0,
        },
        "max_anisotropy 16 exceeds device limit 8",
    );
    assert_message(
        DescriptorValidationError::AnisotropicSamplerRequiresLinearFiltering { max_anisotropy: 4 },
        "anisotropic sampling (4x) requires every filter to be linear",
    );
    assert_message(
        DescriptorValidationError::SamplerBorderColorMismatch {
            uses_border_address_mode: true,
            has_border_color: false,
        },
        "sampler clamp-to-border (true) disagrees with border color (false)",
    );
    assert_message(DescriptorValidationError::ZeroQueryCount, "query count must be nonzero");
    assert_message(
        DescriptorValidationError::QueryCountExceedsLimit { count: 9, limit: 8 },
        "query count 9 exceeds limit 8",
    );
    assert_message(
        DescriptorValidationError::QueryStorageSizeOverflow { count: 7 },
        "query storage size overflowed for count 7",
    );
}

#[test]
fn bind_group_messages() {
    let format = TextureFormat::Rgba8Unorm;
    assert_message(
        DescriptorValidationError::DuplicateBindingNumber { binding: 3 },
        "binding number 3 is duplicated",
    );
    assert_message(
        DescriptorValidationError::EmptyBindingVisibility { binding: 3 },
        "binding 3 visibility must not be empty",
    );
    assert_message(
        DescriptorValidationError::UnknownBindingVisibilityBits { binding: 3, bits: 0x80 },
        "binding 3 has unknown visibility bits 0x80",
    );
    assert_message(
        DescriptorValidationError::BindingArrayMixedWithDynamicBuffer,
        "layout cannot mix binding arrays with dynamic buffer offsets",
    );
    assert_message(
        DescriptorValidationError::ZeroBindingArrayCount { binding: 3 },
        "binding 3 array count is zero",
    );
    assert_message(
        DescriptorValidationError::BindingArrayWithDynamicOffset { binding: 3 },
        "binding array 3 cannot use dynamic buffer offsets",
    );
    assert_message(
        DescriptorValidationError::ZeroMinBindingSize { binding: 3 },
        "binding 3 minimum buffer binding size is zero",
    );
    assert_message(
        DescriptorValidationError::StorageTextureUnsupportedAccess {
            binding: 3,
            format,
            access: StorageTextureAccess::ReadWrite,
        },
        &format!(
            "binding 3 storage texture format {format:?} does not support {:?}",
            StorageTextureAccess::ReadWrite
        ),
    );
    assert_message(
        DescriptorValidationError::BindGroupEntryCountMismatch { actual: 1, expected: 2 },
        "bind group has 1 entries, layout expects 2",
    );
    assert_message(
        DescriptorValidationError::BindGroupEntryAbsentFromLayout { binding: 3 },
        "bind group entry 3 is absent from its layout",
    );
    assert_message(
        DescriptorValidationError::BindGroupResourceKindMismatch { binding: 3 },
        "binding 3 resource kind differs from its layout",
    );
    assert_message(
        DescriptorValidationError::BindGroupArrayShapeMismatch {
            binding: 3,
            expected_count: Some(2),
            actual_count: None,
        },
        "binding 3 array shape None differs from layout Some(2)",
    );
    assert_message(
        DescriptorValidationError::BufferBindingOffsetMisaligned {
            binding: 3,
            offset: 5,
            alignment: 4,
        },
        "buffer binding 3 offset 5 is not aligned to 4",
    );
    assert_message(
        DescriptorValidationError::ZeroBufferBindingSize { binding: 3 },
        "buffer binding 3 size is zero",
    );
    assert_message(
        DescriptorValidationError::BufferBindingRangeOverflow {
            binding: 3,
            offset: 4,
            size: 8,
        },
        "buffer binding 3 range 4..+8 overflows",
    );
    assert_message(
        DescriptorValidationError::BufferBindingRangeOutOfBounds {
            binding: 3,
            offset: 4,
            size: 8,
            buffer_size: 10,
        },
        "buffer binding 3 range 4..+8 exceeds buffer size 10",
    );
    assert_message(
        DescriptorValidationError::BufferBindingBelowMinimumSize {
            binding: 3,
            size: 4,
            minimum: 8,
        },
        "buffer binding 3 size 4 is smaller than layout minimum 8",
    );
    assert_message(
        DescriptorValidationError::StorageBufferBindingSizeMisaligned {
            binding: 3,
            size: 6,
            alignment: 4,
        },
        "storage buffer binding 3 size 6 is not aligned to 4",
    );
    assert_message(
        DescriptorValidationError::ComparisonBindingRequiresComparisonSampler { binding: 3 },
        "comparison binding 3 requires a comparison sampler",
    );
    assert_message(
        DescriptorValidationError::NonComparisonBindingWithComparisonSampler { binding: 3 },
        "non-comparison binding 3 cannot use a comparison sampler",
    );
    assert_message(
        DescriptorValidationError::NonFilteringBindingRequiresNearestSampler { binding: 3 },
        "non-filtering binding 3 requires nearest filtering without anisotropy",
    );
    assert_message(
        DescriptorValidationError::SampledTextureBindingMismatch {
            binding: 3,
            view_format: format,
            view_dimension: TextureViewDimension::D2,
            sample_count: 4,
        },
        &format!(
            "binding 3 texture view ({format:?}, {:?}, 4 samples) does not match sampled-texture layout",
            TextureViewDimension::D2
        ),
    );
    let usage = TextureUsages::COPY_SRC;
    assert_message(
        DescriptorValidationError::StorageTextureBindingLacksUsage { binding: 3, usage },
        &format!("binding 3 texture lacks STORAGE_BINDING usage (has {usage:?})"),
    );
    assert_message(
        DescriptorValidationError::StorageTextureBindingMismatch {
            binding: 3,
            expected_format: format,
            actual_format: TextureFormat::Bgra8Unorm,
            expected_dimension: TextureViewDimension::D2,
            actual_dimension: TextureViewDimension::D3,
            mip_level_count: 2,
            sample_count: 4,
        },
        &format!(
            "binding 3 storage texture view ({:?}, {:?}, 2 mips, 4 samples) disagrees with ({format:?}, {:?})",
            TextureFormat::Bgra8Unorm,
            TextureViewDimension::D3,
            TextureViewDimension::D2
        ),
    );
    assert_message(
        DescriptorValidationError::DynamicBufferBindingMustBeSingular { binding: 3 },
        "dynamic buffer binding 3 must be singular",
    );
    assert_message(
        DescriptorValidationError::UnpreparedBindingArray { kind: "texture" },
        "texture binding array was not prepared",
    );
    assert_message(
        DescriptorValidationError::DescriptorPoolSizeOverflow,
        "descriptor pool size overflows u32",
    );
    assert_message(
        DescriptorValidationError::ResourceArrayUnsupportedByBackend { binding: 3 },
        "binding 3 resource array is unsupported by backend",
    );
    assert_message(
        DescriptorValidationError::SizedBindingExceedsU32 {
            group: 1,
            binding: 3,
            size: 8,
        },
        "sized binding 1:3 buffer size 8 exceeds u32 ABI range",
    );
}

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

#[test]
fn render_pass_messages() {
    let format = TextureFormat::Rgba8Unorm;
    assert_message(
        DescriptorValidationError::RenderPassHasNoAttachments,
        "render pass has no attachments",
    );
    assert_message(
        DescriptorValidationError::AttachmentViewNotSingleMip {
            attachment: "color",
            mip_level_count: 2,
        },
        "color must select exactly one mip level, got 2",
    );
    assert_message(
        DescriptorValidationError::AttachmentViewInvalidDimension {
            attachment: "color",
            dimension: TextureViewDimension::D3,
        },
        &format!(
            "color must use a 2D or 2D-array view, got {:?}",
            TextureViewDimension::D3
        ),
    );
    assert_message(
        DescriptorValidationError::DepthStencilAttachmentHasNoOps,
        "depth/stencil attachment has no operations",
    );
    assert_message(
        DescriptorValidationError::DepthStencilOpsTargetAbsentAspect {
            format,
            aspect: TextureAspect::StencilOnly,
        },
        &format!(
            "depth/stencil operations target an aspect absent from ({format:?}, {:?})",
            TextureAspect::StencilOnly
        ),
    );
    assert_message(
        DescriptorValidationError::InvalidDepthClearValue { value: 2.0 },
        "depth clear value 2 must be finite and in 0.0..=1.0",
    );
    assert_message(
        DescriptorValidationError::IncompatibleResolveAttachment {
            source_format: format,
            destination_format: TextureFormat::Bgra8Unorm,
            source_samples: 4,
            destination_samples: 1,
        },
        &format!(
            "resolve source ({format:?}, 4 samples) is incompatible with target ({:?}, 1 samples)",
            TextureFormat::Bgra8Unorm
        ),
    );
    assert_message(
        DescriptorValidationError::RenderAttachmentGeometryMismatch {
            expected_extent: [1, 2],
            actual_extent: [3, 4],
            expected_samples: 1,
            actual_samples: 4,
            expected_layers: 1,
            actual_layers: 2,
        },
        "render attachment ([3, 4], 4 samples, 2 layers) differs from ([1, 2], 1 samples, 1 layers)",
    );
    assert_message(
        DescriptorValidationError::OverlappingRenderAttachments {
            mip_level: 1,
            array_layer: 2,
        },
        "render attachment subresources overlap at mip 1, layer 2",
    );
    assert_message(
        DescriptorValidationError::ArrayAttachmentRequiresMultiview { layers: 2 },
        "array-layer render attachment (2 layers) requires multiview",
    );
    assert_message(
        DescriptorValidationError::InvalidMultiviewLayerCount { layers: 3 },
        "render attachment layer count 3 is invalid for multiview",
    );
    assert_message(
        DescriptorValidationError::InvalidMultiviewMaskForLayers {
            mask: 0x3,
            expected: 0x1,
            layers: 2,
            max_views: 1,
        },
        "multiview mask 0x3 (expected 0x1) for 2 layers exceeds limit 1",
    );
    assert_message(
        DescriptorValidationError::NonFiniteColorClear,
        "color clear values must be finite",
    );
}

#[test]
fn transfer_and_query_resolve_messages() {
    let usage = BufferUsages::COPY_SRC;
    assert_message(
        DescriptorValidationError::BufferRowStrideNotBlockAligned {
            bytes_per_row: 6,
            block_bytes: 4,
        },
        "buffer row stride 6 is not a multiple of block size 4",
    );
    assert_message(
        DescriptorValidationError::TransferLayoutArithmeticOverflow { field: "offset" },
        "transfer layout offset arithmetic overflowed",
    );
    assert_message(
        DescriptorValidationError::TransferLayoutExceedsRange {
            field: "offset",
            value: 9,
        },
        "transfer layout offset (9) exceeds supported range",
    );
    assert_message(
        DescriptorValidationError::QueryResolveOffsetMisaligned {
            offset: 2,
            alignment: 4,
        },
        "query resolve offset 2 is not aligned to 4",
    );
    assert_message(
        DescriptorValidationError::QueryResolveDestinationOutOfBounds {
            offset: 4,
            size: 8,
            buffer_size: 10,
        },
        "query resolve range 4..+8 exceeds destination buffer size 10",
    );
    assert_message(
        DescriptorValidationError::QueryResolveMissingUsage { usage },
        &format!("query resolve destination lacks QUERY_RESOLVE usage (has {usage:?})"),
    );
}

#[test]
fn submission_and_timestamp_messages() {
    assert_message(
        DescriptorValidationError::QuerySetNotTimestamps {
            actual: QueryType::Occlusion,
        },
        "query set must contain timestamps, got Occlusion",
    );
    assert_message(
        DescriptorValidationError::QueryRangeOutOfBounds {
            start: 2,
            end: 4,
            count: 3,
        },
        "query range 2..4 is empty or exceeds query set count 3",
    );
    assert_message(
        DescriptorValidationError::SubmissionNotSubmitted {
            requested: SubmissionId::new(2).unwrap(),
            latest: Some(SubmissionId::new(1).unwrap()),
        },
        "submission 2 has not been submitted (latest: Some(1))",
    );
    assert_message(
        DescriptorValidationError::SubmissionNotSubmitted {
            requested: SubmissionId::new(2).unwrap(),
            latest: None,
        },
        "submission 2 has not been submitted (latest: None)",
    );
    assert_message(
        DescriptorValidationError::PendingTimestampReadbackConflict,
        "query set already has a different pending timestamp readback",
    );
    assert_message(
        DescriptorValidationError::TimestampSlotRewrittenAfterSubmission {
            slot: 1,
            written_at: SubmissionId::new(3).unwrap(),
            requested_after: SubmissionId::new(2).unwrap(),
        },
        "timestamp slot 1 was rewritten at submission 3 after requested 2",
    );
    assert_message(
        DescriptorValidationError::TimestampSlotNotSubmitted { slot: 1 },
        "timestamp slot 1 has not been submitted",
    );
    assert_message(
        DescriptorValidationError::ReadbackBufferDestroyedWhileReserved,
        "cannot destroy a buffer reserved for readback",
    );
    assert_message(
        DescriptorValidationError::BufferReadbackRangeEmptyOrReversed { start: 4, end: 2 },
        "buffer readback range 4..2 is empty or reversed",
    );
    assert_message(
        DescriptorValidationError::BufferReadbackRangeMisaligned {
            start: 2,
            end: 6,
            start_alignment: 4,
            end_alignment: 4,
        },
        "buffer readback range 2..6 does not satisfy alignments (4, 4)",
    );
    assert_message(
        DescriptorValidationError::BufferReadbackRangeExceedsBuffer {
            end: 12,
            buffer_size: 10,
        },
        "buffer readback end 12 exceeds buffer size 10",
    );
    assert_message(
        DescriptorValidationError::BufferAlreadyHasActiveReadback,
        "buffer already has an active readback",
    );
}

#[test]
fn surface_messages() {
    let format = TextureFormat::Rgba8Unorm;
    let usage = TextureUsages::COPY_SRC;
    assert_message(
        DescriptorValidationError::RawWindowHandleNotSupported { kind: "Wayland" },
        "raw Wayland handle is not supported by raw-window-handle",
    );
    assert_message(
        DescriptorValidationError::RawWindowHandleUnavailable { kind: "Xlib" },
        "raw Xlib handle is unavailable",
    );
    assert_message(
        DescriptorValidationError::NullNativeDisplayHandle { platform: "X11" },
        "X11 display handle is null",
    );
    assert_message(
        DescriptorValidationError::UnsupportedWindowHandle { backend: "Metal" },
        "window handle is unsupported by Metal",
    );
    assert_message(
        DescriptorValidationError::SurfacePresentationUnsupported,
        "selected device cannot present to this surface",
    );
    assert_message(
        DescriptorValidationError::ZeroSurfaceExtent { width: 0, height: 4 },
        "surface extent 0x4 must be nonzero",
    );
    assert_message(
        DescriptorValidationError::EmptySurfaceUsage,
        "surface usage must be nonzero",
    );
    assert_message(
        DescriptorValidationError::ZeroSurfaceFrameLatency,
        "desired maximum frame latency must be nonzero",
    );
    assert_message(
        DescriptorValidationError::SurfaceFrameLatencyOutOfRange {
            requested: 5,
            min: 1,
            max: 3,
        },
        "desired maximum frame latency 5 is outside 1..=3",
    );
    assert_message(
        DescriptorValidationError::SurfaceFormatNotColor { format },
        &format!("surface format {format:?} is not a color format"),
    );
    assert_message(
        DescriptorValidationError::SurfaceFormatUnsupported { format },
        &format!("surface format {format:?} is not supported"),
    );
    assert_message(
        DescriptorValidationError::SurfacePresentModeUnsupported {
            mode: PresentMode::Fifo,
        },
        &format!("present mode {:?} is not supported by surface", PresentMode::Fifo),
    );
    assert_message(
        DescriptorValidationError::SurfaceAlphaModeUnsupported {
            mode: CompositeAlphaMode::Opaque,
        },
        &format!(
            "alpha mode {:?} is not supported by surface",
            CompositeAlphaMode::Opaque
        ),
    );
    assert_message(
        DescriptorValidationError::SurfaceUsageUnsupported { usage },
        &format!("surface usage {usage:?} is not supported"),
    );
    assert_message(
        DescriptorValidationError::SurfaceHasAcquiredFrame,
        "surface already has an acquired frame",
    );
    assert_message(
        DescriptorValidationError::SurfaceNotConfigured,
        "surface must be configured before frame acquisition",
    );
    assert_message(
        DescriptorValidationError::SurfaceFrameIdentityMismatch,
        "surface, token, and texture do not identify the same frame",
    );
    assert_message(
        DescriptorValidationError::SurfaceFrameTextureOwnershipMismatch,
        "transient surface texture does not belong to this frame",
    );
    assert_message(
        DescriptorValidationError::SurfaceFrameTextureCannotBeDestroyed,
        "surface-frame textures are consumed only by present or discard",
    );
    assert_message(
        DescriptorValidationError::DuplicateSurfaceFramePresentation,
        "surface frame was scheduled for presentation more than once",
    );
    assert_message(
        DescriptorValidationError::SurfaceFramePresentationAlreadyScheduled,
        "surface frame presentation was already scheduled",
    );
}

#[test]
fn shared_texture_messages() {
    let format = TextureFormat::Rgba8Unorm;
    assert_message(
        DescriptorValidationError::SharedTextureMustBe2d {
            dimension: TextureDimension::D3,
        },
        &format!("shared texture must be 2D, got {:?}", TextureDimension::D3),
    );
    assert_message(
        DescriptorValidationError::SharedTextureMustBeSingleLayer { layers: 2 },
        "shared texture must have 1 layer, got 2",
    );
    assert_message(
        DescriptorValidationError::SharedTextureMustBeSingleMip { mip_level_count: 2 },
        "shared texture must have 1 mip level, got 2",
    );
    assert_message(
        DescriptorValidationError::SharedTextureMustBeSingleSample { sample_count: 4 },
        "shared texture must have 1 sample, got 4",
    );
    assert_message(
        DescriptorValidationError::SharedTextureFormatUnsupported { format },
        &format!("shared texture must have an uncompressed color format, got {format:?}"),
    );
    assert_message(
        DescriptorValidationError::SharedTextureViewFormatsNotAllowed,
        "shared texture cannot declare alternate view formats",
    );
    assert_message(
        DescriptorValidationError::SharedTextureCannotBeTransient,
        "shared texture cannot be a transient attachment",
    );
    assert_message(
        DescriptorValidationError::SharedMemoryLayoutNotFromBackend { backend: "Vulkan" },
        "shared memory layout was not exported by a Vulkan device",
    );
    assert_message(
        DescriptorValidationError::SharedTextureDescriptorMismatch,
        "descriptor differs from the one the shared memory was exported with",
    );
    assert_message(
        DescriptorValidationError::SharedTextureNoCompatibleMemoryType,
        "no memory type can hold the shared image",
    );
    assert_message(
        DescriptorValidationError::SharedMemoryHandleWrongKind { expected: "dma-buf" },
        "shared texture import requires a dma-buf handle",
    );
    assert_message(
        DescriptorValidationError::SharedMemoryAllocationIncompatible {
            required_size: 16,
            exported_size: 8,
        },
        "exported shared memory (8B) cannot hold image requiring 16B",
    );
    assert_message(
        DescriptorValidationError::SharedMemoryMachPortMissingIoSurface,
        "Mach port names no IOSurface",
    );
    assert_message(
        DescriptorValidationError::SharedTextureExtentMismatch {
            expected: [1, 2],
            actual: [3, 4],
        },
        "shared surface extent [3, 4] differs from descriptor extent [1, 2]",
    );
}
