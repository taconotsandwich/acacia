use std::collections::HashSet;

use acacia_rhi::{
    AddressMode, AddressSpace, BufferDescriptor, BufferUsages, CompareFunction, FilterMode,
    GraphicsCapabilities, GraphicsFeatures, MemoryIntent, MipmapFilterMode, RhiError, RhiResult,
    SamplerBorderColor, SamplerDescriptor, TextureAspect, TextureDescriptor, TextureDimension,
    TextureFormat, TextureFormatFeatures, TextureUsages, TextureViewDescriptor,
    TextureViewDimension,
};
use objc2_metal::{
    MTLCompareFunction, MTLResourceOptions, MTLSamplerAddressMode, MTLSamplerBorderColor,
    MTLSamplerMinMagFilter, MTLSamplerMipFilter, MTLStorageMode, MTLTextureType, MTLTextureUsage,
};

use super::binding_validation::has_depth;

pub(super) fn validate_buffer_descriptor(
    descriptor: &BufferDescriptor,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    let maximum = capabilities.limits.max_buffer_size;
    if descriptor.size == 0 {
        return Err(RhiError::InvalidDescriptor {
            object: "buffer",
            reason: format!("size {} is outside 1..={maximum}", descriptor.size),
        });
    }
    if descriptor.size > maximum {
        return Err(RhiError::LimitExceeded {
            name: "max_buffer_size",
            required: descriptor.size,
            supported: maximum,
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
    capabilities: &GraphicsCapabilities,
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
            if descriptor.size.height != 1 || descriptor.size.depth_or_array_layers != 1 {
                return Err(RhiError::InvalidDescriptor {
                    object: "texture",
                    reason: "1D textures must have height and layer count of 1 and fit the adapter limit"
                        .to_string(),
                });
            }
            if descriptor.size.width > capabilities.limits.max_texture_dimension_1d {
                return Err(RhiError::LimitExceeded {
                    name: "max_texture_dimension_1d",
                    required: u64::from(descriptor.size.width),
                    supported: u64::from(capabilities.limits.max_texture_dimension_1d),
                });
            }
            descriptor.size.width
        }
        TextureDimension::D2 => {
            let required_dimension = descriptor.size.width.max(descriptor.size.height);
            if required_dimension > capabilities.limits.max_texture_dimension_2d {
                return Err(RhiError::LimitExceeded {
                    name: "max_texture_dimension_2d",
                    required: u64::from(required_dimension),
                    supported: u64::from(capabilities.limits.max_texture_dimension_2d),
                });
            }
            if descriptor.size.depth_or_array_layers > capabilities.limits.max_texture_array_layers
            {
                return Err(RhiError::LimitExceeded {
                    name: "max_texture_array_layers",
                    required: u64::from(descriptor.size.depth_or_array_layers),
                    supported: u64::from(capabilities.limits.max_texture_array_layers),
                });
            }
            required_dimension
        }
        TextureDimension::D3 => {
            let required_dimension = descriptor
                .size
                .width
                .max(descriptor.size.height)
                .max(descriptor.size.depth_or_array_layers);
            if required_dimension > capabilities.limits.max_texture_dimension_3d {
                return Err(RhiError::LimitExceeded {
                    name: "max_texture_dimension_3d",
                    required: u64::from(required_dimension),
                    supported: u64::from(capabilities.limits.max_texture_dimension_3d),
                });
            }
            required_dimension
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
            || descriptor.size.depth_or_array_layers != 1
            || descriptor.mip_level_count != 1
            || !descriptor.usage.contains(TextureUsages::RENDER_ATTACHMENT)
            || descriptor.usage.intersects(
                TextureUsages::COPY_SRC | TextureUsages::COPY_DST | TextureUsages::STORAGE_BINDING,
            ))
    {
        return Err(RhiError::InvalidDescriptor {
            object: "texture",
            reason: "multisampled textures must be 2D, single-layer, single-mip render attachments without copy or storage usage"
                .to_string(),
        });
    }
    let (width_multiple, height_multiple) = descriptor.format.block_dimensions();
    if !descriptor.size.width.is_multiple_of(width_multiple)
        || !descriptor.size.height.is_multiple_of(height_multiple)
    {
        return Err(RhiError::InvalidDescriptor {
            object: "texture",
            reason: "texture dimensions do not satisfy the format block-size requirements"
                .to_string(),
        });
    }
    if descriptor.format.is_compressed() && descriptor.dimension == TextureDimension::D3 {
        return Err(RhiError::InvalidDescriptor {
            object: "texture",
            reason: "compressed 3D textures require sliced-3D features outside the RHI contract"
                .to_string(),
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
    source != alternate && source.view_family() == alternate.view_family()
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

pub(super) struct ValidatedTextureView {
    pub(super) format: TextureFormat,
    pub(super) dimension: TextureViewDimension,
    pub(super) mip_level_count: u32,
    pub(super) array_layer_count: u32,
}

pub(super) fn validate_texture_view(
    view: &TextureViewDescriptor,
    texture: &TextureDescriptor,
) -> RhiResult<ValidatedTextureView> {
    let mip_count = view
        .mip_level_count
        .unwrap_or(texture.mip_level_count.saturating_sub(view.base_mip_level));
    let layer_count = texture_view_layers(texture, view);
    if mip_count == 0
        || view
            .base_mip_level
            .checked_add(mip_count)
            .is_none_or(|end| end > texture.mip_level_count)
        || layer_count == 0
        || view
            .base_array_layer
            .checked_add(layer_count)
            .is_none_or(|end| end > texture.size.depth_or_array_layers)
    {
        return Err(RhiError::InvalidDescriptor {
            object: "texture view",
            reason: "subresource range is empty or out of bounds".to_string(),
        });
    }
    let format = view.format.unwrap_or(texture.format);
    if format != texture.format && !texture.view_formats.contains(&format) {
        return Err(RhiError::InvalidDescriptor {
            object: "texture view",
            reason: "format was not declared in the texture view_formats".to_string(),
        });
    }
    if !aspect_is_compatible(texture.format, view.aspect) {
        return Err(RhiError::InvalidDescriptor {
            object: "texture view",
            reason: "aspect is incompatible with the texture format".to_string(),
        });
    }
    let dimension = view
        .dimension
        .unwrap_or_else(|| default_view_dimension(texture));
    let dimension_compatible = match (texture.dimension, dimension) {
        (TextureDimension::D1, TextureViewDimension::D1) => {
            view.base_array_layer == 0 && layer_count == 1
        }
        (TextureDimension::D2, TextureViewDimension::D2) => layer_count == 1,
        (TextureDimension::D2, TextureViewDimension::D2Array) => true,
        (TextureDimension::D2, TextureViewDimension::Cube) => {
            texture.sample_count == 1
                && layer_count == 6
                && texture.size.width == texture.size.height
        }
        (TextureDimension::D2, TextureViewDimension::CubeArray) => {
            texture.sample_count == 1
                && layer_count.is_multiple_of(6)
                && texture.size.width == texture.size.height
        }
        (TextureDimension::D3, TextureViewDimension::D3) => {
            view.base_array_layer == 0 && view.array_layer_count.is_none()
        }
        _ => false,
    };
    if !dimension_compatible {
        return Err(RhiError::InvalidDescriptor {
            object: "texture view",
            reason: "view dimension is incompatible with its layer range".to_string(),
        });
    }
    Ok(ValidatedTextureView {
        format,
        dimension,
        mip_level_count: mip_count,
        array_layer_count: layer_count,
    })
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

pub(super) fn validate_sampler_descriptor(
    descriptor: &SamplerDescriptor,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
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
    if descriptor.max_anisotropy != 1
        && (descriptor.mag_filter != FilterMode::Linear
            || descriptor.min_filter != FilterMode::Linear
            || descriptor.mipmap_filter != MipmapFilterMode::Linear)
    {
        return Err(RhiError::InvalidDescriptor {
            object: "sampler",
            reason: "anisotropic sampling requires every filter to be linear".to_string(),
        });
    }
    if uses_border
        && !capabilities
            .features
            .contains(GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_BORDER)
    {
        return Err(RhiError::RequiredFeatureMissing {
            feature: "ADDRESS_MODE_CLAMP_TO_BORDER",
        });
    }
    if descriptor.border_color == Some(SamplerBorderColor::Zero)
        && !capabilities
            .features
            .contains(GraphicsFeatures::ADDRESS_MODE_CLAMP_TO_ZERO)
    {
        return Err(RhiError::RequiredFeatureMissing {
            feature: "ADDRESS_MODE_CLAMP_TO_ZERO",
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
#[path = "resource_validation_tests.rs"]
mod tests;
