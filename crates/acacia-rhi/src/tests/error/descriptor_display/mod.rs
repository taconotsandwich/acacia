use crate::{
    BufferUsages, DescriptorValidationError, Extent3d, MemoryIntent, ShaderEntryPointId, StorageTextureAccess,
    TextureAspect, TextureDimension, TextureFormat, TextureUsages, TextureViewDimension,
};

mod passes;
mod pipeline;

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
            "multisampled texture (4 samples, {:?}, 2 layers, {usage:?}) \
             must be single-layer 2D render attachment without copy or storage usage",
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
            "multi-planar texture {format:?} ({:?}, {size:?}, 2 mips, 1 samples) \
             must be even-sized 2D of one layer, mip and sample without view formats",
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
