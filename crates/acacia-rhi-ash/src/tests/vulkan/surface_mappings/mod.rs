use acacia_rhi::SurfaceIssue;

use super::*;

fn capabilities(
    current_extent: vk::Extent2D,
    minimum_extent: vk::Extent2D,
    maximum_extent: vk::Extent2D,
) -> vk::SurfaceCapabilitiesKHR {
    vk::SurfaceCapabilitiesKHR {
        min_image_count: 2,
        max_image_count: 4,
        current_extent,
        min_image_extent: minimum_extent,
        max_image_extent: maximum_extent,
        supported_composite_alpha: vk::CompositeAlphaFlagsKHR::OPAQUE
            | vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED,
        supported_usage_flags: vk::ImageUsageFlags::TRANSFER_SRC
            | vk::ImageUsageFlags::COLOR_ATTACHMENT,
        ..Default::default()
    }
}

#[test]
fn format_present_and_alpha_modes_map_in_both_directions() {
    for (rhi, native) in [
        (TextureFormat::Rgba8Unorm, vk::Format::R8G8B8A8_UNORM),
        (TextureFormat::Rgba8UnormSrgb, vk::Format::R8G8B8A8_SRGB),
        (TextureFormat::Bgra8Unorm, vk::Format::B8G8R8A8_UNORM),
        (TextureFormat::Bgra8UnormSrgb, vk::Format::B8G8R8A8_SRGB),
    ] {
        assert_eq!(native_surface_format(rhi), native);
        assert_eq!(rhi_surface_format(native), Some(rhi));
    }
    assert_eq!(rhi_surface_format(vk::Format::R5G6B5_UNORM_PACK16), None);
    for mode in [
        PresentMode::Fifo,
        PresentMode::FifoRelaxed,
        PresentMode::Mailbox,
        PresentMode::Immediate,
    ] {
        assert_eq!(rhi_present_mode(native_present_mode(mode)), Some(mode));
    }
    let supported =
        vk::CompositeAlphaFlagsKHR::OPAQUE | vk::CompositeAlphaFlagsKHR::POST_MULTIPLIED;
    assert_eq!(
        native_alpha_mode(CompositeAlphaMode::Auto, supported),
        Some(vk::CompositeAlphaFlagsKHR::OPAQUE)
    );
    for (rhi, native) in [
        (
            CompositeAlphaMode::Opaque,
            vk::CompositeAlphaFlagsKHR::OPAQUE,
        ),
        (
            CompositeAlphaMode::Premultiplied,
            vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED,
        ),
        (
            CompositeAlphaMode::PostMultiplied,
            vk::CompositeAlphaFlagsKHR::POST_MULTIPLIED,
        ),
        (
            CompositeAlphaMode::Inherit,
            vk::CompositeAlphaFlagsKHR::INHERIT,
        ),
    ] {
        assert_eq!(native_alpha_mode(rhi, native), Some(native));
        assert_eq!(rhi_alpha_mode(native), Some(rhi));
    }
}

#[test]
fn capabilities_translate_image_limits_flags_and_named_values() {
    let native = capabilities(
        vk::Extent2D {
            width: 1280,
            height: 720,
        },
        vk::Extent2D {
            width: 64,
            height: 64,
        },
        vk::Extent2D {
            width: 4096,
            height: 4096,
        },
    );
    let formats = [
        vk::SurfaceFormatKHR {
            format: vk::Format::B8G8R8A8_SRGB,
            color_space: vk::ColorSpaceKHR::SRGB_NONLINEAR,
        },
        vk::SurfaceFormatKHR {
            format: vk::Format::R5G6B5_UNORM_PACK16,
            color_space: vk::ColorSpaceKHR::SRGB_NONLINEAR,
        },
    ];
    let translated = translate_capabilities(
        native,
        &formats,
        &[vk::PresentModeKHR::FIFO, vk::PresentModeKHR::MAILBOX],
    );

    assert_eq!(translated.formats, vec![TextureFormat::Bgra8UnormSrgb]);
    assert_eq!(
        translated.present_modes,
        vec![PresentMode::Fifo, PresentMode::Mailbox]
    );
    assert_eq!(
        translated.alpha_modes,
        vec![
            CompositeAlphaMode::Auto,
            CompositeAlphaMode::Opaque,
            CompositeAlphaMode::Premultiplied,
        ]
    );
    assert_eq!(
        translated.usages,
        TextureUsages::COPY_SRC | TextureUsages::RENDER_ATTACHMENT
    );
    assert_eq!(translated.max_frame_latency, Some(3));

    let unbounded = translate_capabilities(
        vk::SurfaceCapabilitiesKHR {
            max_image_count: 0,
            ..native
        },
        &formats,
        &[vk::PresentModeKHR::FIFO],
    );
    assert_eq!(unbounded.max_frame_latency, None);
}

#[test]
fn image_count_and_extent_are_clamped_to_surface_limits() {
    assert_eq!(clamp_image_count(1, 2, 4), 2);
    assert_eq!(clamp_image_count(8, 2, 4), 4);
    assert_eq!(clamp_image_count(8, 2, 0), 8);
    assert_eq!(image_count_for_latency(2), 3);
    assert_eq!(image_count_for_latency(u32::MAX), u32::MAX);

    let deferred = capabilities(
        vk::Extent2D {
            width: u32::MAX,
            height: u32::MAX,
        },
        vk::Extent2D {
            width: 320,
            height: 240,
        },
        vk::Extent2D {
            width: 1920,
            height: 1080,
        },
    );
    assert_eq!(
        select_extent(
            deferred,
            vk::Extent2D {
                width: 200,
                height: 1200,
            }
        ),
        vk::Extent2D {
            width: 320,
            height: 1080,
        }
    );

    let fixed = capabilities(
        vk::Extent2D {
            width: 800,
            height: 600,
        },
        vk::Extent2D {
            width: 1,
            height: 1,
        },
        vk::Extent2D {
            width: 4096,
            height: 4096,
        },
    );
    assert_eq!(
        select_extent(
            fixed,
            vk::Extent2D {
                width: 1024,
                height: 768,
            }
        ),
        vk::Extent2D {
            width: 800,
            height: 600,
        }
    );
}

#[test]
fn configuration_rejects_a_format_the_surface_does_not_offer() {
    let formats = [vk::SurfaceFormatKHR {
        format: vk::Format::B8G8R8A8_UNORM,
        color_space: vk::ColorSpaceKHR::SRGB_NONLINEAR,
    }];
    assert!(matches!(
        select_surface_format(&formats, TextureFormat::Rgba8Unorm),
        Err(RhiError::InvalidDescriptor { .. })
    ));
}

#[test]
fn acquisition_keeps_suboptimal_but_splits_out_of_date() {
    assert_eq!(acquired_image(Ok((3, true))).unwrap(), (3, true));
    assert!(matches!(
        acquired_image(Err(vk::Result::ERROR_OUT_OF_DATE_KHR)),
        Err(RhiError::Surface(SurfaceIssue::Outdated))
    ));
}
