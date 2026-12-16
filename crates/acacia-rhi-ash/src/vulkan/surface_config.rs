use acacia_rhi::{DescriptorValidationError, RhiError, RhiResult, SurfaceConfiguration};
use ash::vk;

use super::surface_mappings::{
    clamp_image_count, image_count_for_latency, native_alpha_mode, native_present_mode, native_surface_format,
    native_surface_usage, select_extent, select_surface_format,
};

pub(super) struct SurfaceDetails {
    pub capabilities: vk::SurfaceCapabilitiesKHR,
    pub formats: Vec<vk::SurfaceFormatKHR>,
    pub present_modes: Vec<vk::PresentModeKHR>,
}

pub(super) struct SwapchainPlan {
    pub image_count: u32,
    pub extent: vk::Extent2D,
    pub surface_format: vk::SurfaceFormatKHR,
    pub usage: vk::ImageUsageFlags,
    pub present_mode: vk::PresentModeKHR,
    pub alpha_mode: vk::CompositeAlphaFlagsKHR,
    pub view_formats: Vec<vk::Format>,
    pub mutable_format: bool,
}

pub(super) fn validate_configuration(configuration: &SurfaceConfiguration) -> RhiResult<()> {
    if configuration.width == 0 || configuration.height == 0 {
        return Err(RhiError::InvalidDescriptor {
            object: "surface configuration",
            reason: DescriptorValidationError::ZeroSurfaceExtent {
                width: configuration.width,
                height: configuration.height,
            },
        });
    }
    if configuration.usage.is_empty() {
        return Err(RhiError::InvalidDescriptor {
            object: "surface configuration",
            reason: DescriptorValidationError::EmptySurfaceUsage,
        });
    }
    if configuration.desired_maximum_frame_latency == 0 {
        return Err(RhiError::InvalidDescriptor {
            object: "surface configuration",
            reason: DescriptorValidationError::ZeroSurfaceFrameLatency,
        });
    }
    for &format in &configuration.view_formats {
        if format.view_family().linear != configuration.format.view_family().linear {
            return Err(RhiError::InvalidDescriptor {
                object: "surface configuration",
                reason: DescriptorValidationError::IncompatibleViewFormat {
                    texture_format: configuration.format,
                    view_format: format,
                },
            });
        }
    }
    Ok(())
}

pub(super) fn configuration_plan(
    configuration: &SurfaceConfiguration,
    details: &SurfaceDetails,
    mutable_format_enabled: bool,
) -> RhiResult<SwapchainPlan> {
    let surface_format = select_surface_format(&details.formats, configuration.format)?;
    let present_mode = native_present_mode(configuration.present_mode);
    if !details.present_modes.contains(&present_mode) {
        return Err(RhiError::InvalidDescriptor {
            object: "surface configuration",
            reason: DescriptorValidationError::SurfacePresentModeUnsupported {
                mode: configuration.present_mode,
            },
        });
    }
    let alpha_mode = native_alpha_mode(configuration.alpha_mode, details.capabilities.supported_composite_alpha)
        .ok_or(RhiError::InvalidDescriptor {
            object: "surface configuration",
            reason: DescriptorValidationError::SurfaceAlphaModeUnsupported {
                mode: configuration.alpha_mode,
            },
        })?;
    let usage = native_surface_usage(configuration.usage);
    if !details.capabilities.supported_usage_flags.contains(usage) {
        return Err(RhiError::InvalidDescriptor {
            object: "surface configuration",
            reason: DescriptorValidationError::SurfaceUsageUnsupported {
                usage: configuration.usage,
            },
        });
    }
    let mut view_formats = vec![surface_format.format];
    for format in &configuration.view_formats {
        let native = native_surface_format(*format);
        if !view_formats.contains(&native) {
            view_formats.push(native);
        }
    }
    let mutable_format = view_formats.len() > 1;
    if mutable_format && !mutable_format_enabled {
        return Err(RhiError::Unsupported {
            operation: "Vulkan swapchain views with an alternate format",
        });
    }
    Ok(SwapchainPlan {
        image_count: clamp_image_count(
            image_count_for_latency(configuration.desired_maximum_frame_latency),
            details.capabilities.min_image_count,
            details.capabilities.max_image_count,
        ),
        extent: select_extent(
            details.capabilities,
            vk::Extent2D {
                width: configuration.width,
                height: configuration.height,
            },
        ),
        surface_format,
        usage,
        present_mode,
        alpha_mode,
        view_formats,
        mutable_format,
    })
}

#[cfg(test)]
#[path = "../tests/vulkan/surface_config/mod.rs"]
mod tests;
