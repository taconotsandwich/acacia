use acacia_rhi::{Extent3d, MemoryIntent, TextureDimension, TextureFormat};

use super::*;

fn descriptor() -> TextureDescriptor {
    TextureDescriptor {
        label: None,
        size: Extent3d {
            width: 8,
            height: 4,
            depth_or_array_layers: 2,
        },
        mip_level_count: 2,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8Unorm,
        usage: TextureUsages::RENDER_ATTACHMENT,
        memory: MemoryIntent::GpuOnly,
        view_formats: Vec::new(),
    }
}

fn properties() -> vk::ImageFormatProperties {
    vk::ImageFormatProperties::default()
        .max_extent(vk::Extent3D {
            width: 8,
            height: 4,
            depth: 1,
        })
        .max_mip_levels(2)
        .max_array_layers(2)
        .sample_counts(vk::SampleCountFlags::TYPE_1)
        .max_resource_size(1_024)
}

fn limits() -> vk::PhysicalDeviceLimits {
    vk::PhysicalDeviceLimits {
        max_framebuffer_width: 8,
        max_framebuffer_height: 4,
        max_framebuffer_layers: 2,
        framebuffer_color_sample_counts: vk::SampleCountFlags::TYPE_1,
        framebuffer_depth_sample_counts: vk::SampleCountFlags::TYPE_1,
        framebuffer_stencil_sample_counts: vk::SampleCountFlags::TYPE_1,
        ..Default::default()
    }
}

#[test]
fn exact_image_and_framebuffer_limits_accept_the_boundary() {
    let descriptor = descriptor();
    let create_info = create_info(&descriptor, vk::Format::R8G8B8A8_UNORM, false);

    assert!(validate_format_properties(&descriptor, &create_info, properties(), &limits()).is_ok());
    assert!(validate_resource_size(1_024, 1_024).is_ok());
}

#[test]
fn exact_image_limits_reject_unsupported_values() {
    let descriptor = descriptor();
    let create_info = create_info(&descriptor, vk::Format::R8G8B8A8_UNORM, false);
    let mut invalid = properties();
    invalid.max_extent.width = 7;
    assert!(validate_format_properties(&descriptor, &create_info, invalid, &limits()).is_err());
    invalid = properties();
    invalid.max_mip_levels = 1;
    assert!(validate_format_properties(&descriptor, &create_info, invalid, &limits()).is_err());
    invalid = properties();
    invalid.max_array_layers = 1;
    assert!(validate_format_properties(&descriptor, &create_info, invalid, &limits()).is_err());
    invalid = properties();
    invalid.sample_counts = vk::SampleCountFlags::TYPE_2;
    assert!(validate_format_properties(&descriptor, &create_info, invalid, &limits()).is_err());
    invalid = properties();
    invalid.max_resource_size = 0;
    assert!(validate_format_properties(&descriptor, &create_info, invalid, &limits()).is_err());
    assert!(validate_resource_size(1_025, 1_024).is_err());
}

#[test]
fn tight_texture_footprint_is_checked_before_creation() {
    let descriptor = descriptor();
    let create_info = create_info(&descriptor, vk::Format::R8G8B8A8_UNORM, false);
    let too_small = properties().max_resource_size(319);

    assert!(validate_format_properties(&descriptor, &create_info, too_small, &limits()).is_err());
}

#[test]
fn attachment_limits_are_checked_beyond_image_format_limits() {
    let descriptor = descriptor();
    let create_info = create_info(&descriptor, vk::Format::R8G8B8A8_UNORM, false);
    let framebuffer_limits = vk::PhysicalDeviceLimits {
        max_framebuffer_width: 7,
        max_framebuffer_height: 4,
        max_framebuffer_layers: 2,
        framebuffer_color_sample_counts: vk::SampleCountFlags::TYPE_1,
        ..Default::default()
    };

    assert!(validate_format_properties(&descriptor, &create_info, properties(), &framebuffer_limits).is_err());

    let framebuffer_samples = vk::PhysicalDeviceLimits {
        max_framebuffer_width: 8,
        max_framebuffer_height: 4,
        max_framebuffer_layers: 2,
        framebuffer_color_sample_counts: vk::SampleCountFlags::TYPE_2,
        ..Default::default()
    };
    assert!(validate_format_properties(&descriptor, &create_info, properties(), &framebuffer_samples).is_err());
}

#[test]
fn two_plane_resource_size_sums_both_planes_at_their_extents() {
    let descriptor = TextureDescriptor {
        size: Extent3d {
            width: 4,
            height: 4,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        format: TextureFormat::Nv12,
        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        ..descriptor()
    };
    let size = minimum_resource_size(&descriptor, vk::Format::G8_B8R8_2PLANE_420_UNORM).unwrap();
    // 4x4 luma (16 B) + 2x2 chroma * 2 bytes/texel (8 B) = 24 bytes.
    assert_eq!(size, 24);
}
