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
    assert!(
        image_usage(
            TextureUsages::RENDER_ATTACHMENT,
            TextureFormat::Rgba8Unorm,
            true
        )
        .contains(vk::ImageUsageFlags::TRANSIENT_ATTACHMENT)
    );
}

#[test]
fn view_usage_is_view_capable_and_intersects_parent_with_format_support() {
    let parent =
        TextureUsages::COPY_SRC | TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT;
    let allowed = TextureUsages::COPY_SRC | TextureUsages::TEXTURE_BINDING;

    assert_eq!(
        image_view_usage(parent, allowed, TextureFormat::Rgba8Unorm),
        vk::ImageUsageFlags::SAMPLED
    );
    assert!(
        image_view_usage(
            TextureUsages::COPY_SRC,
            TextureUsages::COPY_SRC,
            TextureFormat::Rgba8Unorm
        )
        .is_empty()
    );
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
