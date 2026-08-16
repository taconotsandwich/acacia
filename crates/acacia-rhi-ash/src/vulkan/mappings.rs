use acacia_rhi::{
    AddressMode, BufferUsages, CompareFunction, FilterMode, MipmapFilterMode, SamplerBorderColor,
    TextureAspect, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
    TextureViewDimension,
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
        (
            BufferUsages::INDIRECT,
            vk::BufferUsageFlags::INDIRECT_BUFFER,
        ),
        (
            BufferUsages::QUERY_RESOLVE,
            vk::BufferUsageFlags::TRANSFER_DST,
        ),
    ] {
        if usage.contains(rhi) {
            native |= vulkan;
        }
    }
    native
}

pub(super) fn image_usage(
    usage: TextureUsages,
    format: TextureFormat,
    transient: bool,
) -> vk::ImageUsageFlags {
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
    let view_capable = TextureUsages::TEXTURE_BINDING
        | TextureUsages::STORAGE_BINDING
        | TextureUsages::RENDER_ATTACHMENT;
    image_usage(parent & format_allowed & view_capable, format, false)
}

pub(super) fn image_flags(descriptor: &TextureDescriptor) -> vk::ImageCreateFlags {
    let mut flags = vk::ImageCreateFlags::empty();
    if !descriptor.view_formats.is_empty() {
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

pub(super) const fn image_extent(
    dimension: TextureDimension,
    size: acacia_rhi::Extent3d,
) -> vk::Extent3D {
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

pub(super) const fn image_array_layers(
    dimension: TextureDimension,
    depth_or_array_layers: u32,
) -> u32 {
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

pub(super) const fn mipmap_mode(value: MipmapFilterMode) -> vk::SamplerMipmapMode {
    match value {
        MipmapFilterMode::Nearest => vk::SamplerMipmapMode::NEAREST,
        MipmapFilterMode::Linear => vk::SamplerMipmapMode::LINEAR,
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
        SamplerBorderColor::TransparentBlack | SamplerBorderColor::Zero => {
            vk::BorderColor::FLOAT_TRANSPARENT_BLACK
        }
        SamplerBorderColor::OpaqueBlack => vk::BorderColor::FLOAT_OPAQUE_BLACK,
        SamplerBorderColor::OpaqueWhite => vk::BorderColor::FLOAT_OPAQUE_WHITE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_rhi::{Extent3d, MemoryIntent};

    #[test]
    fn buffer_usages_include_internal_readback_destination_capability() {
        let all = BufferUsages::all();
        assert_eq!(
            buffer_usage(all),
            vk::BufferUsageFlags::TRANSFER_SRC
                | vk::BufferUsageFlags::TRANSFER_DST
                | vk::BufferUsageFlags::INDEX_BUFFER
                | vk::BufferUsageFlags::VERTEX_BUFFER
                | vk::BufferUsageFlags::UNIFORM_BUFFER
                | vk::BufferUsageFlags::STORAGE_BUFFER
                | vk::BufferUsageFlags::INDIRECT_BUFFER
        );
        assert_eq!(
            buffer_usage(BufferUsages::MAP_READ),
            vk::BufferUsageFlags::TRANSFER_DST
        );
    }

    #[test]
    fn texture_usages_choose_the_attachment_class() {
        let common = TextureUsages::COPY_SRC
            | TextureUsages::COPY_DST
            | TextureUsages::TEXTURE_BINDING
            | TextureUsages::STORAGE_BINDING
            | TextureUsages::RENDER_ATTACHMENT;
        assert_eq!(
            image_usage(common, TextureFormat::Rgba8Unorm, false),
            vk::ImageUsageFlags::TRANSFER_SRC
                | vk::ImageUsageFlags::TRANSFER_DST
                | vk::ImageUsageFlags::SAMPLED
                | vk::ImageUsageFlags::STORAGE
                | vk::ImageUsageFlags::COLOR_ATTACHMENT
        );
        assert_eq!(
            image_usage(common, TextureFormat::Depth32Float, false),
            vk::ImageUsageFlags::TRANSFER_SRC
                | vk::ImageUsageFlags::TRANSFER_DST
                | vk::ImageUsageFlags::SAMPLED
                | vk::ImageUsageFlags::STORAGE
                | vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT
        );
        assert!(image_usage(
            TextureUsages::RENDER_ATTACHMENT,
            TextureFormat::Rgba8Unorm,
            true
        )
        .contains(vk::ImageUsageFlags::TRANSIENT_ATTACHMENT));
    }

    #[test]
    fn view_usage_is_view_capable_and_intersects_parent_with_format_support() {
        let parent = TextureUsages::COPY_SRC
            | TextureUsages::TEXTURE_BINDING
            | TextureUsages::RENDER_ATTACHMENT;
        let allowed = TextureUsages::COPY_SRC | TextureUsages::TEXTURE_BINDING;

        assert_eq!(
            image_view_usage(parent, allowed, TextureFormat::Rgba8Unorm),
            vk::ImageUsageFlags::SAMPLED
        );
        assert!(image_view_usage(
            TextureUsages::COPY_SRC,
            TextureUsages::COPY_SRC,
            TextureFormat::Rgba8Unorm
        )
        .is_empty());
    }

    #[test]
    fn dimensions_samples_views_and_aspects_map_exhaustively() {
        let size = Extent3d {
            width: 8,
            height: 4,
            depth_or_array_layers: 3,
        };
        assert_eq!(image_type(TextureDimension::D1), vk::ImageType::TYPE_1D);
        assert_eq!(image_type(TextureDimension::D2), vk::ImageType::TYPE_2D);
        assert_eq!(image_type(TextureDimension::D3), vk::ImageType::TYPE_3D);
        assert_eq!(
            image_extent(TextureDimension::D1, size),
            vk::Extent3D {
                width: 8,
                height: 1,
                depth: 1
            }
        );
        assert_eq!(
            image_extent(TextureDimension::D2, size),
            vk::Extent3D {
                width: 8,
                height: 4,
                depth: 1
            }
        );
        assert_eq!(
            image_extent(TextureDimension::D3, size),
            vk::Extent3D {
                width: 8,
                height: 4,
                depth: 3
            }
        );
        assert_eq!(image_array_layers(TextureDimension::D1, 1), 1);
        assert_eq!(image_array_layers(TextureDimension::D2, 3), 3);
        assert_eq!(image_array_layers(TextureDimension::D3, 3), 1);
        assert_eq!(
            [1, 2, 4, 8, 16].map(sample_count),
            [
                vk::SampleCountFlags::TYPE_1,
                vk::SampleCountFlags::TYPE_2,
                vk::SampleCountFlags::TYPE_4,
                vk::SampleCountFlags::TYPE_8,
                vk::SampleCountFlags::TYPE_16,
            ]
        );
        assert_eq!(
            image_view_type(TextureViewDimension::D1),
            vk::ImageViewType::TYPE_1D
        );
        assert_eq!(
            image_view_type(TextureViewDimension::D2),
            vk::ImageViewType::TYPE_2D
        );
        assert_eq!(
            image_view_type(TextureViewDimension::D2Array),
            vk::ImageViewType::TYPE_2D_ARRAY
        );
        assert_eq!(
            image_view_type(TextureViewDimension::Cube),
            vk::ImageViewType::CUBE
        );
        assert_eq!(
            image_view_type(TextureViewDimension::CubeArray),
            vk::ImageViewType::CUBE_ARRAY
        );
        assert_eq!(
            image_view_type(TextureViewDimension::D3),
            vk::ImageViewType::TYPE_3D
        );
        assert_eq!(
            image_aspects(TextureFormat::Rgba8Unorm, TextureAspect::All),
            vk::ImageAspectFlags::COLOR
        );
        assert_eq!(
            image_aspects(TextureFormat::Depth32Float, TextureAspect::All),
            vk::ImageAspectFlags::DEPTH
        );
        assert_eq!(
            image_aspects(TextureFormat::Stencil8, TextureAspect::All),
            vk::ImageAspectFlags::STENCIL
        );
        assert_eq!(
            image_aspects(TextureFormat::Depth24PlusStencil8, TextureAspect::All),
            vk::ImageAspectFlags::DEPTH | vk::ImageAspectFlags::STENCIL
        );
        assert_eq!(
            image_aspects(TextureFormat::Depth24PlusStencil8, TextureAspect::DepthOnly),
            vk::ImageAspectFlags::DEPTH
        );
        assert_eq!(
            image_aspects(
                TextureFormat::Depth24PlusStencil8,
                TextureAspect::StencilOnly
            ),
            vk::ImageAspectFlags::STENCIL
        );
    }

    #[test]
    fn image_flags_cover_mutable_and_cube_views() {
        let descriptor = TextureDescriptor {
            label: None,
            size: Extent3d {
                width: 8,
                height: 8,
                depth_or_array_layers: 6,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING,
            memory: MemoryIntent::GpuOnly,
            view_formats: vec![TextureFormat::Rgba8UnormSrgb],
        };
        assert_eq!(
            image_flags(&descriptor),
            vk::ImageCreateFlags::MUTABLE_FORMAT | vk::ImageCreateFlags::CUBE_COMPATIBLE
        );
    }

    #[test]
    fn sampler_enums_map_exhaustively() {
        assert_eq!(
            address_mode(AddressMode::ClampToEdge),
            vk::SamplerAddressMode::CLAMP_TO_EDGE
        );
        assert_eq!(
            address_mode(AddressMode::Repeat),
            vk::SamplerAddressMode::REPEAT
        );
        assert_eq!(
            address_mode(AddressMode::MirrorRepeat),
            vk::SamplerAddressMode::MIRRORED_REPEAT
        );
        assert_eq!(
            address_mode(AddressMode::ClampToBorder),
            vk::SamplerAddressMode::CLAMP_TO_BORDER
        );
        assert_eq!(filter(FilterMode::Nearest), vk::Filter::NEAREST);
        assert_eq!(filter(FilterMode::Linear), vk::Filter::LINEAR);
        assert_eq!(
            mipmap_mode(MipmapFilterMode::Nearest),
            vk::SamplerMipmapMode::NEAREST
        );
        assert_eq!(
            mipmap_mode(MipmapFilterMode::Linear),
            vk::SamplerMipmapMode::LINEAR
        );
        let comparisons = [
            (CompareFunction::Never, vk::CompareOp::NEVER),
            (CompareFunction::Less, vk::CompareOp::LESS),
            (CompareFunction::Equal, vk::CompareOp::EQUAL),
            (CompareFunction::LessEqual, vk::CompareOp::LESS_OR_EQUAL),
            (CompareFunction::Greater, vk::CompareOp::GREATER),
            (CompareFunction::NotEqual, vk::CompareOp::NOT_EQUAL),
            (
                CompareFunction::GreaterEqual,
                vk::CompareOp::GREATER_OR_EQUAL,
            ),
            (CompareFunction::Always, vk::CompareOp::ALWAYS),
        ];
        for (rhi, vulkan) in comparisons {
            assert_eq!(compare_op(rhi), vulkan);
        }
        assert_eq!(
            border_color(SamplerBorderColor::TransparentBlack),
            vk::BorderColor::FLOAT_TRANSPARENT_BLACK
        );
        assert_eq!(
            border_color(SamplerBorderColor::Zero),
            vk::BorderColor::FLOAT_TRANSPARENT_BLACK
        );
        assert_eq!(
            border_color(SamplerBorderColor::OpaqueBlack),
            vk::BorderColor::FLOAT_OPAQUE_BLACK
        );
        assert_eq!(
            border_color(SamplerBorderColor::OpaqueWhite),
            vk::BorderColor::FLOAT_OPAQUE_WHITE
        );
    }
}
