use super::*;
use acacia_rhi::{CompositeAlphaMode, PresentMode, TextureFormat, TextureUsages};

#[test]
fn configuration_plan_rejects_unsupported_usage() {
    let details = SurfaceDetails {
        capabilities: vk::SurfaceCapabilitiesKHR {
            min_image_count: 2,
            max_image_count: 4,
            current_extent: vk::Extent2D { width: 64, height: 64 },
            min_image_extent: vk::Extent2D { width: 1, height: 1 },
            max_image_extent: vk::Extent2D {
                width: 4096,
                height: 4096,
            },
            supported_composite_alpha: vk::CompositeAlphaFlagsKHR::OPAQUE,
            supported_usage_flags: vk::ImageUsageFlags::COLOR_ATTACHMENT,
            ..Default::default()
        },
        formats: vec![vk::SurfaceFormatKHR {
            format: vk::Format::B8G8R8A8_UNORM,
            color_space: vk::ColorSpaceKHR::SRGB_NONLINEAR,
        }],
        present_modes: vec![vk::PresentModeKHR::FIFO],
    };
    let mut config = SurfaceConfiguration {
        usage: TextureUsages::COPY_SRC,
        format: TextureFormat::Bgra8Unorm,
        width: 64,
        height: 64,
        present_mode: PresentMode::Fifo,
        alpha_mode: CompositeAlphaMode::Opaque,
        desired_maximum_frame_latency: 2,
        view_formats: Vec::new(),
    };
    assert!(matches!(
        configuration_plan(&config, &details, false),
        Err(RhiError::InvalidDescriptor {
            object: "surface configuration",
            ..
        })
    ));
    config.usage = TextureUsages::RENDER_ATTACHMENT;
    assert!(configuration_plan(&config, &details, false).is_ok());
}
