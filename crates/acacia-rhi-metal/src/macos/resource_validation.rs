use std::collections::HashSet;

use acacia_rhi::{
    AddressMode, AddressSpace, BufferDescriptor, BufferUsages, CompareFunction, FilterMode,
    MemoryIntent, MipmapFilterMode, RhiError, RhiResult, SamplerBorderColor, SamplerDescriptor,
    TextureAspect, TextureDescriptor, TextureDimension, TextureFormat, TextureFormatFeatures,
    TextureUsages, TextureViewDescriptor, TextureViewDimension,
};
use objc2_metal::{
    MTLCompareFunction, MTLResourceOptions, MTLSamplerAddressMode, MTLSamplerBorderColor,
    MTLSamplerMinMagFilter, MTLSamplerMipFilter, MTLStorageMode, MTLTextureType, MTLTextureUsage,
};

use super::{binding_validation::has_depth, formats::is_compressed};

pub(super) fn validate_buffer_descriptor(
    descriptor: &BufferDescriptor,
    maximum: u64,
) -> RhiResult<()> {
    if descriptor.size == 0 || descriptor.size > maximum {
        return Err(RhiError::InvalidDescriptor {
            object: "buffer",
            reason: format!("size {} is outside 1..={maximum}", descriptor.size),
        });
    }
    if descriptor.usage.is_empty() {
        return Err(RhiError::InvalidDescriptor {
            object: "buffer",
            reason: "usage must not be empty".to_string(),
        });
    }
    if descriptor.usage.contains(BufferUsages::MAP_READ) {
        if !(BufferUsages::MAP_READ | BufferUsages::COPY_DST).contains(descriptor.usage) {
            return Err(RhiError::InvalidDescriptor {
                object: "buffer",
                reason: "MAP_READ may only be combined with COPY_DST".to_string(),
            });
        }
        if descriptor.memory != MemoryIntent::CpuReadback {
            return Err(RhiError::InvalidDescriptor {
                object: "buffer",
                reason: "MAP_READ requires CpuReadback memory".to_string(),
            });
        }
    }
    if descriptor.memory == MemoryIntent::TransientAttachment {
        return Err(RhiError::InvalidDescriptor {
            object: "buffer",
            reason: "transient attachment memory is only valid for textures".to_string(),
        });
    }
    Ok(())
}

pub(super) fn buffer_resource_options(
    memory: MemoryIntent,
    address_space: Option<AddressSpace>,
) -> MTLResourceOptions {
    match (memory, address_space) {
        (MemoryIntent::GpuOnly | MemoryIntent::TransientAttachment, _) => {
            MTLResourceOptions::StorageModePrivate
        }
        (
            MemoryIntent::CpuWriteOnce | MemoryIntent::CpuWriteOften | MemoryIntent::CpuReadback,
            Some(AddressSpace::Separate),
        ) => MTLResourceOptions::StorageModeManaged,
        (
            MemoryIntent::CpuWriteOnce | MemoryIntent::CpuWriteOften | MemoryIntent::CpuReadback,
            _,
        ) => MTLResourceOptions::StorageModeShared,
    }
}

pub(super) fn validate_texture_descriptor(
    descriptor: &TextureDescriptor,
    capabilities: &acacia_rhi::GraphicsCapabilities,
) -> RhiResult<()> {
    if descriptor.size.width == 0
        || descriptor.size.height == 0
        || descriptor.size.depth_or_array_layers == 0
        || descriptor.mip_level_count == 0
        || descriptor.sample_count == 0
        || descriptor.usage.is_empty()
    {
        return Err(RhiError::InvalidDescriptor {
            object: "texture",
            reason: "extent, mip count, sample count, and usage must be nonzero".to_string(),
        });
    }
    let format = capabilities
        .formats
        .iter()
        .find(|value| value.format == descriptor.format)
        .ok_or_else(|| RhiError::InvalidDescriptor {
            object: "texture",
            reason: "format is not supported by this adapter".to_string(),
        })?;
    if !format.allowed_usages.contains(descriptor.usage) {
        return Err(RhiError::UsageMismatch {
            reason: "texture format does not support every requested usage".to_string(),
        });
    }
    let maximum_dimension = match descriptor.dimension {
        TextureDimension::D1 => {
            if descriptor.size.height != 1
                || descriptor.size.width > capabilities.limits.max_texture_dimension_1d
                || descriptor.size.depth_or_array_layers
                    > capabilities.limits.max_texture_array_layers
            {
                return Err(RhiError::InvalidDescriptor {
                    object: "texture",
                    reason: "1D texture extent or array length exceeds the adapter limits"
                        .to_string(),
                });
            }
            descriptor.size.width
        }
        TextureDimension::D2 => {
            if descriptor.size.width > capabilities.limits.max_texture_dimension_2d
                || descriptor.size.height > capabilities.limits.max_texture_dimension_2d
                || descriptor.size.depth_or_array_layers
                    > capabilities.limits.max_texture_array_layers
            {
                return Err(RhiError::InvalidDescriptor {
                    object: "texture",
                    reason: "2D texture extent or array length exceeds the adapter limits"
                        .to_string(),
                });
            }
            descriptor.size.width.max(descriptor.size.height)
        }
        TextureDimension::D3 => {
            if descriptor.size.width > capabilities.limits.max_texture_dimension_3d
                || descriptor.size.height > capabilities.limits.max_texture_dimension_3d
                || descriptor.size.depth_or_array_layers
                    > capabilities.limits.max_texture_dimension_3d
            {
                return Err(RhiError::InvalidDescriptor {
                    object: "texture",
                    reason: "3D texture extent exceeds the adapter limit".to_string(),
                });
            }
            descriptor
                .size
                .width
                .max(descriptor.size.height)
                .max(descriptor.size.depth_or_array_layers)
        }
    };
    let maximum_mips = u32::BITS - maximum_dimension.leading_zeros();
    if descriptor.mip_level_count > maximum_mips {
        return Err(RhiError::InvalidDescriptor {
            object: "texture",
            reason: "mip count exceeds the texture extent".to_string(),
        });
    }
    let sample_feature = match descriptor.sample_count {
        1 => None,
        2 => Some(TextureFormatFeatures::MULTISAMPLE_X2),
        4 => Some(TextureFormatFeatures::MULTISAMPLE_X4),
        8 => Some(TextureFormatFeatures::MULTISAMPLE_X8),
        16 => Some(TextureFormatFeatures::MULTISAMPLE_X16),
        _ => {
            return Err(RhiError::InvalidDescriptor {
                object: "texture",
                reason: "sample count is not supported".to_string(),
            });
        }
    };
    if sample_feature.is_some_and(|feature| !format.features.contains(feature)) {
        return Err(RhiError::InvalidDescriptor {
            object: "texture",
            reason: "format does not support the requested sample count".to_string(),
        });
    }
    if descriptor.sample_count > 1
        && (descriptor.dimension != TextureDimension::D2
            || descriptor.mip_level_count != 1
            || descriptor.usage.intersects(
                TextureUsages::COPY_SRC | TextureUsages::COPY_DST | TextureUsages::STORAGE_BINDING,
            ))
    {
        return Err(RhiError::InvalidDescriptor {
            object: "texture",
            reason: "multisampled textures must be 2D, single-mip, and non-copy/storage"
                .to_string(),
        });
    }
    if is_compressed(descriptor.format) && descriptor.dimension != TextureDimension::D2 {
        return Err(RhiError::InvalidDescriptor {
            object: "texture",
            reason: "compressed Metal textures are limited to 2D in this backend".to_string(),
        });
    }
    if descriptor.view_formats.contains(&descriptor.format) {
        return Err(RhiError::InvalidDescriptor {
            object: "texture",
            reason: "view_formats must contain only alternate formats".to_string(),
        });
    }
    let mut view_formats = HashSet::with_capacity(descriptor.view_formats.len());
    for alternate in &descriptor.view_formats {
        if !view_formats.insert(*alternate)
            || !is_view_format_compatible(descriptor.format, *alternate)
            || !capabilities
                .formats
                .iter()
                .any(|format| format.format == *alternate)
        {
            return Err(RhiError::InvalidDescriptor {
                object: "texture",
                reason: "view formats must be unique, supported linear/sRGB counterparts"
                    .to_string(),
            });
        }
    }
    Ok(())
}

pub(super) fn is_view_format_compatible(source: TextureFormat, alternate: TextureFormat) -> bool {
    matches!(
        (source, alternate),
        (TextureFormat::Rgba8Unorm, TextureFormat::Rgba8UnormSrgb)
            | (TextureFormat::Rgba8UnormSrgb, TextureFormat::Rgba8Unorm)
            | (TextureFormat::Bgra8Unorm, TextureFormat::Bgra8UnormSrgb)
            | (TextureFormat::Bgra8UnormSrgb, TextureFormat::Bgra8Unorm)
    )
}

pub(super) fn texture_type(descriptor: &TextureDescriptor) -> MTLTextureType {
    match (
        descriptor.dimension,
        descriptor.sample_count > 1,
        descriptor.size.depth_or_array_layers > 1,
    ) {
        (TextureDimension::D1, _, false) => MTLTextureType::Type1D,
        (TextureDimension::D1, _, true) => MTLTextureType::Type1DArray,
        (TextureDimension::D2, true, false) => MTLTextureType::Type2DMultisample,
        (TextureDimension::D2, true, true) => MTLTextureType::Type2DMultisampleArray,
        (TextureDimension::D2, false, false) => MTLTextureType::Type2D,
        (TextureDimension::D2, false, true) => MTLTextureType::Type2DArray,
        (TextureDimension::D3, _, _) => MTLTextureType::Type3D,
    }
}

pub(super) fn texture_depth(descriptor: &TextureDescriptor) -> usize {
    if descriptor.dimension == TextureDimension::D3 {
        descriptor.size.depth_or_array_layers as usize
    } else {
        1
    }
}

pub(super) fn texture_array_length(descriptor: &TextureDescriptor) -> usize {
    if descriptor.dimension == TextureDimension::D3 {
        1
    } else {
        descriptor.size.depth_or_array_layers as usize
    }
}

pub(super) fn texture_storage_mode(
    memory: MemoryIntent,
    address_space: Option<AddressSpace>,
) -> MTLStorageMode {
    match (memory, address_space) {
        (MemoryIntent::GpuOnly | MemoryIntent::TransientAttachment, _) => MTLStorageMode::Private,
        (
            MemoryIntent::CpuWriteOnce | MemoryIntent::CpuWriteOften | MemoryIntent::CpuReadback,
            Some(AddressSpace::Separate),
        ) => MTLStorageMode::Managed,
        (
            MemoryIntent::CpuWriteOnce | MemoryIntent::CpuWriteOften | MemoryIntent::CpuReadback,
            _,
        ) => MTLStorageMode::Shared,
    }
}

pub(super) fn texture_usage(descriptor: &TextureDescriptor) -> MTLTextureUsage {
    let mut usage = MTLTextureUsage::Unknown;
    if descriptor.usage.contains(TextureUsages::TEXTURE_BINDING) {
        usage |= MTLTextureUsage::ShaderRead;
    }
    if descriptor.usage.contains(TextureUsages::STORAGE_BINDING) {
        usage |= MTLTextureUsage::ShaderRead | MTLTextureUsage::ShaderWrite;
    }
    if descriptor.usage.contains(TextureUsages::RENDER_ATTACHMENT) {
        usage |= MTLTextureUsage::RenderTarget;
    }
    if !descriptor.view_formats.is_empty()
        || matches!(
            descriptor.format,
            TextureFormat::Depth24PlusStencil8 | TextureFormat::Depth32FloatStencil8
        )
    {
        usage |= MTLTextureUsage::PixelFormatView;
    }
    usage
}

pub(super) fn validate_texture_view_descriptor(
    source: &TextureDescriptor,
    view: &TextureViewDescriptor,
) -> RhiResult<()> {
    let mip_count = view
        .mip_level_count
        .unwrap_or_else(|| source.mip_level_count.saturating_sub(view.base_mip_level));
    let layer_count = texture_view_layers(source, view);
    if mip_count == 0
        || view
            .base_mip_level
            .checked_add(mip_count)
            .is_none_or(|end| end > source.mip_level_count)
        || layer_count == 0
        || source.dimension != TextureDimension::D3
            && view
                .base_array_layer
                .checked_add(layer_count)
                .is_none_or(|end| end > source.size.depth_or_array_layers)
    {
        return Err(RhiError::InvalidDescriptor {
            object: "texture view",
            reason: "subresource range is empty or out of bounds".to_string(),
        });
    }
    if let Some(format) = view.format {
        if format != source.format && !source.view_formats.contains(&format) {
            return Err(RhiError::InvalidDescriptor {
                object: "texture view",
                reason: "format was not declared in the texture view_formats".to_string(),
            });
        }
    }
    if !aspect_is_compatible(source.format, view.aspect) {
        return Err(RhiError::InvalidDescriptor {
            object: "texture view",
            reason: "aspect is incompatible with the texture format".to_string(),
        });
    }
    let dimension = view
        .dimension
        .unwrap_or_else(|| default_view_dimension(source));
    let dimension_compatible = match (source.dimension, dimension) {
        (TextureDimension::D1, TextureViewDimension::D1) => layer_count == 1,
        (TextureDimension::D2, TextureViewDimension::D2) => layer_count == 1,
        (TextureDimension::D2, TextureViewDimension::D2Array) => true,
        (TextureDimension::D2, TextureViewDimension::Cube) => {
            source.sample_count == 1 && layer_count == 6 && source.size.width == source.size.height
        }
        (TextureDimension::D2, TextureViewDimension::CubeArray) => {
            source.sample_count == 1
                && layer_count.is_multiple_of(6)
                && source.size.width == source.size.height
        }
        (TextureDimension::D3, TextureViewDimension::D3) => {
            view.base_array_layer == 0 && view.array_layer_count.is_none_or(|count| count == 1)
        }
        _ => false,
    };
    if !dimension_compatible {
        return Err(RhiError::InvalidDescriptor {
            object: "texture view",
            reason: "view dimension is incompatible with its layer range".to_string(),
        });
    }
    Ok(())
}

pub(super) fn aspect_is_compatible(format: TextureFormat, aspect: TextureAspect) -> bool {
    match aspect {
        TextureAspect::All => true,
        TextureAspect::DepthOnly => has_depth(format),
        TextureAspect::StencilOnly => matches!(
            format,
            TextureFormat::Stencil8
                | TextureFormat::Depth24PlusStencil8
                | TextureFormat::Depth32FloatStencil8
        ),
    }
}

pub(super) fn view_format(
    source: acacia_rhi::TextureFormat,
    descriptor: &TextureViewDescriptor,
) -> acacia_rhi::TextureFormat {
    descriptor.format.unwrap_or(source)
}

pub(super) fn default_view_dimension(source: &TextureDescriptor) -> TextureViewDimension {
    match (source.dimension, source.size.depth_or_array_layers > 1) {
        (TextureDimension::D1, _) => TextureViewDimension::D1,
        (TextureDimension::D2, false) => TextureViewDimension::D2,
        (TextureDimension::D2, true) => TextureViewDimension::D2Array,
        (TextureDimension::D3, _) => TextureViewDimension::D3,
    }
}

pub(super) fn texture_view_layers(
    source: &TextureDescriptor,
    descriptor: &TextureViewDescriptor,
) -> u32 {
    if source.dimension == TextureDimension::D3 {
        1
    } else {
        descriptor.array_layer_count.unwrap_or_else(|| {
            source
                .size
                .depth_or_array_layers
                .saturating_sub(descriptor.base_array_layer)
        })
    }
}

pub(super) fn view_texture_type(
    dimension: TextureViewDimension,
    sample_count: u32,
) -> MTLTextureType {
    match (dimension, sample_count > 1) {
        (TextureViewDimension::D1, _) => MTLTextureType::Type1D,
        (TextureViewDimension::D2, false) => MTLTextureType::Type2D,
        (TextureViewDimension::D2, true) => MTLTextureType::Type2DMultisample,
        (TextureViewDimension::D2Array, false) => MTLTextureType::Type2DArray,
        (TextureViewDimension::D2Array, true) => MTLTextureType::Type2DMultisampleArray,
        (TextureViewDimension::Cube, _) => MTLTextureType::TypeCube,
        (TextureViewDimension::CubeArray, _) => MTLTextureType::TypeCubeArray,
        (TextureViewDimension::D3, _) => MTLTextureType::Type3D,
    }
}

pub(super) fn validate_sampler_descriptor(descriptor: &SamplerDescriptor) -> RhiResult<()> {
    if !descriptor.lod_min_clamp.is_finite()
        || !descriptor.lod_max_clamp.is_finite()
        || descriptor.lod_min_clamp < 0.0
        || descriptor.lod_min_clamp > descriptor.lod_max_clamp
        || descriptor.max_anisotropy == 0
    {
        return Err(RhiError::InvalidDescriptor {
            object: "sampler",
            reason: "LOD clamps or anisotropy are invalid".to_string(),
        });
    }
    let uses_border = [
        descriptor.address_mode_u,
        descriptor.address_mode_v,
        descriptor.address_mode_w,
    ]
    .contains(&AddressMode::ClampToBorder);
    if uses_border != descriptor.border_color.is_some() {
        return Err(RhiError::InvalidDescriptor {
            object: "sampler",
            reason: "border color must be present exactly when clamp-to-border is used".to_string(),
        });
    }
    Ok(())
}

pub(super) fn min_mag_filter(value: FilterMode) -> MTLSamplerMinMagFilter {
    match value {
        FilterMode::Nearest => MTLSamplerMinMagFilter::Nearest,
        FilterMode::Linear => MTLSamplerMinMagFilter::Linear,
    }
}
pub(super) fn mip_filter(value: MipmapFilterMode) -> MTLSamplerMipFilter {
    match value {
        MipmapFilterMode::Nearest => MTLSamplerMipFilter::Nearest,
        MipmapFilterMode::Linear => MTLSamplerMipFilter::Linear,
    }
}
pub(super) fn address_mode(
    value: AddressMode,
    border: Option<SamplerBorderColor>,
) -> MTLSamplerAddressMode {
    match value {
        AddressMode::ClampToEdge => MTLSamplerAddressMode::ClampToEdge,
        AddressMode::Repeat => MTLSamplerAddressMode::Repeat,
        AddressMode::MirrorRepeat => MTLSamplerAddressMode::MirrorRepeat,
        AddressMode::ClampToBorder if border == Some(SamplerBorderColor::Zero) => {
            MTLSamplerAddressMode::ClampToZero
        }
        AddressMode::ClampToBorder => MTLSamplerAddressMode::ClampToBorderColor,
    }
}
pub(super) fn border_color(value: SamplerBorderColor) -> MTLSamplerBorderColor {
    match value {
        SamplerBorderColor::TransparentBlack | SamplerBorderColor::Zero => {
            MTLSamplerBorderColor::TransparentBlack
        }
        SamplerBorderColor::OpaqueBlack => MTLSamplerBorderColor::OpaqueBlack,
        SamplerBorderColor::OpaqueWhite => MTLSamplerBorderColor::OpaqueWhite,
    }
}
pub(crate) fn compare_function(value: CompareFunction) -> MTLCompareFunction {
    match value {
        CompareFunction::Never => MTLCompareFunction::Never,
        CompareFunction::Less => MTLCompareFunction::Less,
        CompareFunction::Equal => MTLCompareFunction::Equal,
        CompareFunction::LessEqual => MTLCompareFunction::LessEqual,
        CompareFunction::Greater => MTLCompareFunction::Greater,
        CompareFunction::NotEqual => MTLCompareFunction::NotEqual,
        CompareFunction::GreaterEqual => MTLCompareFunction::GreaterEqual,
        CompareFunction::Always => MTLCompareFunction::Always,
    }
}

#[cfg(test)]
mod memory_policy_tests {
    use super::*;

    #[test]
    fn mapped_read_buffer_regression_requires_copy_dst_and_cpu_readback() {
        // Old wgpu enforced the usage subset but ignored intent; old Metal rejected only
        // GpuOnly intent and allowed any mapped usage combination.
        let descriptor = |usage, memory| BufferDescriptor {
            label: None,
            size: 16,
            usage,
            memory,
        };

        assert!(validate_buffer_descriptor(
            &descriptor(
                BufferUsages::MAP_READ | BufferUsages::COPY_DST,
                MemoryIntent::CpuReadback,
            ),
            1024,
        )
        .is_ok());
        for invalid in [
            descriptor(BufferUsages::MAP_READ, MemoryIntent::CpuWriteOften),
            descriptor(
                BufferUsages::MAP_READ | BufferUsages::VERTEX,
                MemoryIntent::CpuReadback,
            ),
        ] {
            assert!(validate_buffer_descriptor(&invalid, 1024).is_err());
        }
    }

    #[test]
    fn transient_attachment_buffer_regression_is_rejected() {
        // Old wgpu rejected this descriptor; old Metal accepted it as private storage.
        let descriptor = BufferDescriptor {
            label: None,
            size: 16,
            usage: BufferUsages::COPY_DST,
            memory: MemoryIntent::TransientAttachment,
        };

        assert!(validate_buffer_descriptor(&descriptor, 1024).is_err());
    }

    #[test]
    fn cpu_visible_resources_use_managed_storage_only_for_separate_memory() {
        for intent in [
            MemoryIntent::CpuWriteOnce,
            MemoryIntent::CpuWriteOften,
            MemoryIntent::CpuReadback,
        ] {
            assert_eq!(
                buffer_resource_options(intent, Some(AddressSpace::Unified)),
                MTLResourceOptions::StorageModeShared
            );
            assert_eq!(
                buffer_resource_options(intent, Some(AddressSpace::Separate)),
                MTLResourceOptions::StorageModeManaged
            );
            assert_eq!(
                texture_storage_mode(intent, Some(AddressSpace::Unified)),
                MTLStorageMode::Shared
            );
            assert_eq!(
                texture_storage_mode(intent, Some(AddressSpace::Separate)),
                MTLStorageMode::Managed
            );
            for uncertain in [None, Some(AddressSpace::Mixed), Some(AddressSpace::Unknown)] {
                assert_eq!(
                    buffer_resource_options(intent, uncertain),
                    MTLResourceOptions::StorageModeShared
                );
                assert_eq!(
                    texture_storage_mode(intent, uncertain),
                    MTLStorageMode::Shared
                );
            }
        }
    }

    #[test]
    fn separate_memory_cpu_readback_stays_cpu_visible() {
        assert_ne!(
            buffer_resource_options(MemoryIntent::CpuReadback, Some(AddressSpace::Separate)),
            MTLResourceOptions::StorageModePrivate
        );
        assert_ne!(
            texture_storage_mode(MemoryIntent::CpuReadback, Some(AddressSpace::Separate)),
            MTLStorageMode::Private
        );
    }

    #[test]
    fn uncertain_memory_topologies_choose_the_coherent_policy() {
        for address_space in [None, Some(AddressSpace::Mixed), Some(AddressSpace::Unknown)] {
            assert_eq!(
                buffer_resource_options(MemoryIntent::CpuReadback, address_space),
                MTLResourceOptions::StorageModeShared
            );
        }
    }

    #[test]
    fn gpu_only_resources_remain_private_on_every_memory_topology() {
        assert_eq!(
            buffer_resource_options(MemoryIntent::GpuOnly, Some(AddressSpace::Unified)),
            MTLResourceOptions::StorageModePrivate
        );
        assert_eq!(
            buffer_resource_options(MemoryIntent::GpuOnly, Some(AddressSpace::Separate)),
            MTLResourceOptions::StorageModePrivate
        );
        for intent in [MemoryIntent::GpuOnly, MemoryIntent::TransientAttachment] {
            assert_eq!(
                texture_storage_mode(intent, Some(AddressSpace::Unified)),
                MTLStorageMode::Private
            );
            assert_eq!(
                texture_storage_mode(intent, Some(AddressSpace::Separate)),
                MTLStorageMode::Private
            );
        }
    }
}
