use acacia_rhi::{
    AddressMode, AddressSpace, CompareFunction, FilterMode, MemoryIntent, MipmapFilterMode,
    SamplerBorderColor, TextureAspect, TextureDescriptor, TextureDimension, TextureFormat,
    TextureUsages, TextureViewDimension,
};
use objc2_metal::{
    MTLCompareFunction, MTLResourceOptions, MTLSamplerAddressMode, MTLSamplerBorderColor,
    MTLSamplerMinMagFilter, MTLSamplerMipFilter, MTLStorageMode, MTLTextureType, MTLTextureUsage,
};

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
        || (descriptor.format.has_depth_aspect() && descriptor.format.has_stencil_aspect())
    {
        usage |= MTLTextureUsage::PixelFormatView;
    }
    usage
}

pub(super) fn aspect_is_compatible(format: TextureFormat, aspect: TextureAspect) -> bool {
    format.supports_aspect(aspect)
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
