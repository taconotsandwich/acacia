use acacia_core::{CompareFunction, FilterMode};
use acacia_rhi::{
    AddressMode, BufferUsages, SamplerBorderColor, TextureAspect, TextureDescriptor, TextureDimension, TextureFormat,
    TextureUsages, TextureViewDimension,
};
use ash::vk;

pub(super) fn buffer_usage(usage: BufferUsages) -> vk::BufferUsageFlags {
    let mut native = vk::BufferUsageFlags::empty();
    for (rhi, vulkan) in [
        // Vulkan has no map usage bit, but requires a nonempty usage mask. MAP_READ buffers are
        // readback destinations, so TRANSFER_DST is the compatible native capability.
        (BufferUsages::MAP_READ, vk::BufferUsageFlags::TRANSFER_DST),
        (BufferUsages::COPY_SRC, vk::BufferUsageFlags::TRANSFER_SRC),
        (BufferUsages::COPY_DST, vk::BufferUsageFlags::TRANSFER_DST),
        (BufferUsages::INDEX, vk::BufferUsageFlags::INDEX_BUFFER),
        (BufferUsages::VERTEX, vk::BufferUsageFlags::VERTEX_BUFFER),
        (BufferUsages::UNIFORM, vk::BufferUsageFlags::UNIFORM_BUFFER),
        (BufferUsages::STORAGE, vk::BufferUsageFlags::STORAGE_BUFFER),
        (BufferUsages::INDIRECT, vk::BufferUsageFlags::INDIRECT_BUFFER),
        (BufferUsages::QUERY_RESOLVE, vk::BufferUsageFlags::TRANSFER_DST),
    ] {
        if usage.contains(rhi) {
            native |= vulkan;
        }
    }
    native
}

pub(super) fn image_usage(usage: TextureUsages, format: TextureFormat, transient: bool) -> vk::ImageUsageFlags {
    let mut native = vk::ImageUsageFlags::empty();
    for (rhi, vulkan) in [
        (TextureUsages::COPY_SRC, vk::ImageUsageFlags::TRANSFER_SRC),
        (TextureUsages::COPY_DST, vk::ImageUsageFlags::TRANSFER_DST),
        (TextureUsages::TEXTURE_BINDING, vk::ImageUsageFlags::SAMPLED),
        (TextureUsages::STORAGE_BINDING, vk::ImageUsageFlags::STORAGE),
    ] {
        if usage.contains(rhi) {
            native |= vulkan;
        }
    }
    if usage.contains(TextureUsages::RENDER_ATTACHMENT) {
        native |= if format.has_depth_aspect() || format.has_stencil_aspect() {
            vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT
        } else {
            vk::ImageUsageFlags::COLOR_ATTACHMENT
        };
    }
    if transient {
        native |= vk::ImageUsageFlags::TRANSIENT_ATTACHMENT;
    }
    native
}

pub(super) fn image_view_usage(
    parent: TextureUsages,
    format_allowed: TextureUsages,
    format: TextureFormat,
) -> vk::ImageUsageFlags {
    let view_capable =
        TextureUsages::TEXTURE_BINDING | TextureUsages::STORAGE_BINDING | TextureUsages::RENDER_ATTACHMENT;
    image_usage(parent & format_allowed & view_capable, format, false)
}

pub(super) fn image_flags(descriptor: &TextureDescriptor) -> vk::ImageCreateFlags {
    let mut flags = vk::ImageCreateFlags::empty();
    // A plane view reads its plane as a single-plane format, which Vulkan
    // allows only on a mutable-format image.
    if !descriptor.view_formats.is_empty() || descriptor.format.is_multi_planar() {
        flags |= vk::ImageCreateFlags::MUTABLE_FORMAT;
    }
    if descriptor.dimension == TextureDimension::D2
        && descriptor.sample_count == 1
        && descriptor.size.width == descriptor.size.height
        && descriptor.size.depth_or_array_layers >= 6
    {
        flags |= vk::ImageCreateFlags::CUBE_COMPATIBLE;
    }
    flags
}

pub(super) const fn image_type(dimension: TextureDimension) -> vk::ImageType {
    match dimension {
        TextureDimension::D1 => vk::ImageType::TYPE_1D,
        TextureDimension::D2 => vk::ImageType::TYPE_2D,
        TextureDimension::D3 => vk::ImageType::TYPE_3D,
    }
}

pub(super) const fn image_extent(dimension: TextureDimension, size: acacia_rhi::Extent3d) -> vk::Extent3D {
    vk::Extent3D {
        width: size.width,
        height: match dimension {
            TextureDimension::D1 => 1,
            TextureDimension::D2 | TextureDimension::D3 => size.height,
        },
        depth: match dimension {
            TextureDimension::D3 => size.depth_or_array_layers,
            TextureDimension::D1 | TextureDimension::D2 => 1,
        },
    }
}

pub(super) const fn image_array_layers(dimension: TextureDimension, depth_or_array_layers: u32) -> u32 {
    match dimension {
        TextureDimension::D1 | TextureDimension::D2 => depth_or_array_layers,
        TextureDimension::D3 => 1,
    }
}

pub(super) fn sample_count(count: u32) -> vk::SampleCountFlags {
    match count {
        1 => vk::SampleCountFlags::TYPE_1,
        2 => vk::SampleCountFlags::TYPE_2,
        4 => vk::SampleCountFlags::TYPE_4,
        8 => vk::SampleCountFlags::TYPE_8,
        16 => vk::SampleCountFlags::TYPE_16,
        _ => unreachable!("sample count was validated by acacia-rhi"),
    }
}

pub(super) const fn image_view_type(dimension: TextureViewDimension) -> vk::ImageViewType {
    match dimension {
        TextureViewDimension::D1 => vk::ImageViewType::TYPE_1D,
        TextureViewDimension::D2 => vk::ImageViewType::TYPE_2D,
        TextureViewDimension::D2Array => vk::ImageViewType::TYPE_2D_ARRAY,
        TextureViewDimension::Cube => vk::ImageViewType::CUBE,
        TextureViewDimension::CubeArray => vk::ImageViewType::CUBE_ARRAY,
        TextureViewDimension::D3 => vk::ImageViewType::TYPE_3D,
    }
}

pub(super) fn image_aspects(format: TextureFormat, aspect: TextureAspect) -> vk::ImageAspectFlags {
    match aspect {
        TextureAspect::DepthOnly => vk::ImageAspectFlags::DEPTH,
        TextureAspect::StencilOnly => vk::ImageAspectFlags::STENCIL,
        TextureAspect::Plane0 => vk::ImageAspectFlags::PLANE_0,
        TextureAspect::Plane1 => vk::ImageAspectFlags::PLANE_1,
        TextureAspect::All => match (format.has_depth_aspect(), format.has_stencil_aspect()) {
            (true, true) => vk::ImageAspectFlags::DEPTH | vk::ImageAspectFlags::STENCIL,
            (true, false) => vk::ImageAspectFlags::DEPTH,
            (false, true) => vk::ImageAspectFlags::STENCIL,
            (false, false) => vk::ImageAspectFlags::COLOR,
        },
    }
}

pub(super) const fn address_mode(value: AddressMode) -> vk::SamplerAddressMode {
    match value {
        AddressMode::ClampToEdge => vk::SamplerAddressMode::CLAMP_TO_EDGE,
        AddressMode::Repeat => vk::SamplerAddressMode::REPEAT,
        AddressMode::MirrorRepeat => vk::SamplerAddressMode::MIRRORED_REPEAT,
        AddressMode::ClampToBorder => vk::SamplerAddressMode::CLAMP_TO_BORDER,
    }
}

pub(super) const fn filter(value: FilterMode) -> vk::Filter {
    match value {
        FilterMode::Nearest => vk::Filter::NEAREST,
        FilterMode::Linear => vk::Filter::LINEAR,
    }
}

pub(super) const fn mipmap_mode(value: FilterMode) -> vk::SamplerMipmapMode {
    match value {
        FilterMode::Nearest => vk::SamplerMipmapMode::NEAREST,
        FilterMode::Linear => vk::SamplerMipmapMode::LINEAR,
    }
}

pub(super) const fn compare_op(value: CompareFunction) -> vk::CompareOp {
    match value {
        CompareFunction::Never => vk::CompareOp::NEVER,
        CompareFunction::Less => vk::CompareOp::LESS,
        CompareFunction::Equal => vk::CompareOp::EQUAL,
        CompareFunction::LessEqual => vk::CompareOp::LESS_OR_EQUAL,
        CompareFunction::Greater => vk::CompareOp::GREATER,
        CompareFunction::NotEqual => vk::CompareOp::NOT_EQUAL,
        CompareFunction::GreaterEqual => vk::CompareOp::GREATER_OR_EQUAL,
        CompareFunction::Always => vk::CompareOp::ALWAYS,
    }
}

pub(super) const fn border_color(value: SamplerBorderColor) -> vk::BorderColor {
    match value {
        SamplerBorderColor::TransparentBlack | SamplerBorderColor::Zero => vk::BorderColor::FLOAT_TRANSPARENT_BLACK,
        SamplerBorderColor::OpaqueBlack => vk::BorderColor::FLOAT_OPAQUE_BLACK,
        SamplerBorderColor::OpaqueWhite => vk::BorderColor::FLOAT_OPAQUE_WHITE,
    }
}

#[cfg(test)]
#[path = "../tests/vulkan/mappings/mod.rs"]
mod tests;
