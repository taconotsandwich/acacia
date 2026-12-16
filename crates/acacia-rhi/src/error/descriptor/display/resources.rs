use std::fmt;

use super::super::DescriptorValidationError;

impl DescriptorValidationError {
    /// Buffer and memory allocation messages.
    pub(super) fn fmt_buffer_and_memory(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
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
            _ => unreachable!("fmt_buffer_and_memory received a variant outside its group"),
        }
    }

    /// Texture and texture view messages.
    pub(super) fn fmt_texture(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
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
            _ => unreachable!("fmt_texture received a variant outside its group"),
        }
    }

    /// Sampler and query set messages.
    pub(super) fn fmt_sampler_and_query(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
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
            _ => unreachable!("fmt_sampler_and_query received a variant outside its group"),
        }
    }

    /// Bind group layout and bind group messages.
    pub(super) fn fmt_bind_group(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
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
            _ => unreachable!("fmt_bind_group received a variant outside its group"),
        }
    }
}
