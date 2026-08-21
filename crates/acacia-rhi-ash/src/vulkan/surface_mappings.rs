use acacia_rhi::{
    CompositeAlphaMode, PresentMode, RhiError, RhiResult, SurfaceCapabilities, TextureFormat,
    TextureUsages,
};
use ash::vk;

use super::{
    error::surface_error,
    formats::{all_texture_formats, vulkan_format_candidates},
};

pub(super) fn native_surface_format(format: TextureFormat) -> vk::Format {
    vulkan_format_candidates(format)[0]
}

pub(super) fn rhi_surface_format(format: vk::Format) -> Option<TextureFormat> {
    all_texture_formats().into_iter().find(|candidate| {
        !candidate.has_depth_aspect()
            && !candidate.has_stencil_aspect()
            && vulkan_format_candidates(*candidate).contains(&format)
    })
}

pub(super) const fn native_present_mode(mode: PresentMode) -> vk::PresentModeKHR {
    match mode {
        PresentMode::Fifo => vk::PresentModeKHR::FIFO,
        PresentMode::FifoRelaxed => vk::PresentModeKHR::FIFO_RELAXED,
        PresentMode::Mailbox => vk::PresentModeKHR::MAILBOX,
        PresentMode::Immediate => vk::PresentModeKHR::IMMEDIATE,
    }
}

pub(super) const fn rhi_present_mode(mode: vk::PresentModeKHR) -> Option<PresentMode> {
    match mode {
        vk::PresentModeKHR::FIFO => Some(PresentMode::Fifo),
        vk::PresentModeKHR::FIFO_RELAXED => Some(PresentMode::FifoRelaxed),
        vk::PresentModeKHR::MAILBOX => Some(PresentMode::Mailbox),
        vk::PresentModeKHR::IMMEDIATE => Some(PresentMode::Immediate),
        _ => None,
    }
}

pub(super) fn rhi_alpha_mode(mode: vk::CompositeAlphaFlagsKHR) -> Option<CompositeAlphaMode> {
    if mode == vk::CompositeAlphaFlagsKHR::OPAQUE {
        Some(CompositeAlphaMode::Opaque)
    } else if mode == vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED {
        Some(CompositeAlphaMode::Premultiplied)
    } else if mode == vk::CompositeAlphaFlagsKHR::POST_MULTIPLIED {
        Some(CompositeAlphaMode::PostMultiplied)
    } else if mode == vk::CompositeAlphaFlagsKHR::INHERIT {
        Some(CompositeAlphaMode::Inherit)
    } else {
        None
    }
}

pub(super) fn native_alpha_mode(
    mode: CompositeAlphaMode,
    supported: vk::CompositeAlphaFlagsKHR,
) -> Option<vk::CompositeAlphaFlagsKHR> {
    let requested = match mode {
        CompositeAlphaMode::Auto => {
            return ALPHA_MODES
                .iter()
                .map(|(native, _)| *native)
                .find(|native| supported.contains(*native));
        }
        CompositeAlphaMode::Opaque => vk::CompositeAlphaFlagsKHR::OPAQUE,
        CompositeAlphaMode::Premultiplied => vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED,
        CompositeAlphaMode::PostMultiplied => vk::CompositeAlphaFlagsKHR::POST_MULTIPLIED,
        CompositeAlphaMode::Inherit => vk::CompositeAlphaFlagsKHR::INHERIT,
    };
    supported.contains(requested).then_some(requested)
}

pub(super) fn native_surface_usage(usage: TextureUsages) -> vk::ImageUsageFlags {
    let mut native = vk::ImageUsageFlags::empty();
    for (rhi, vulkan) in SURFACE_USAGES {
        if usage.contains(rhi) {
            native |= vulkan;
        }
    }
    native
}

fn rhi_surface_usages(usage: vk::ImageUsageFlags) -> TextureUsages {
    let mut rhi = TextureUsages::empty();
    for (candidate, native) in SURFACE_USAGES {
        if usage.contains(native) {
            rhi |= candidate;
        }
    }
    rhi
}

pub(super) fn translate_capabilities(
    native: vk::SurfaceCapabilitiesKHR,
    formats: &[vk::SurfaceFormatKHR],
    present_modes: &[vk::PresentModeKHR],
) -> SurfaceCapabilities {
    let mut translated_formats = Vec::new();
    for format in formats
        .iter()
        .filter_map(|format| rhi_surface_format(format.format))
    {
        if !translated_formats.contains(&format) {
            translated_formats.push(format);
        }
    }

    let mut translated_present_modes = Vec::new();
    for mode in present_modes
        .iter()
        .filter_map(|mode| rhi_present_mode(*mode))
    {
        if !translated_present_modes.contains(&mode) {
            translated_present_modes.push(mode);
        }
    }

    let mut alpha_modes = Vec::new();
    if !native.supported_composite_alpha.is_empty() {
        alpha_modes.push(CompositeAlphaMode::Auto);
    }
    alpha_modes.extend(ALPHA_MODES.iter().filter_map(|(mode, _)| {
        if native.supported_composite_alpha.contains(*mode) {
            rhi_alpha_mode(*mode)
        } else {
            None
        }
    }));

    SurfaceCapabilities {
        formats: translated_formats,
        present_modes: translated_present_modes,
        alpha_modes,
        usages: rhi_surface_usages(native.supported_usage_flags),
        max_frame_latency: native.max_image_count.checked_sub(1),
    }
}

pub(super) fn select_surface_format(
    formats: &[vk::SurfaceFormatKHR],
    requested: TextureFormat,
) -> RhiResult<vk::SurfaceFormatKHR> {
    if requested.has_depth_aspect() || requested.has_stencil_aspect() {
        return Err(RhiError::InvalidDescriptor {
            object: "surface configuration",
            reason: format!("format {requested:?} is not a color format"),
        });
    }
    let native = native_surface_format(requested);
    formats
        .iter()
        .copied()
        .find(|offered| offered.format == native)
        .or_else(|| {
            formats
                .iter()
                .find(|offered| offered.format == vk::Format::UNDEFINED)
                .map(|offered| vk::SurfaceFormatKHR {
                    format: native,
                    color_space: offered.color_space,
                })
        })
        .ok_or_else(|| RhiError::InvalidDescriptor {
            object: "surface configuration",
            reason: format!("format {requested:?} is not offered by the surface"),
        })
}

pub(super) const fn clamp_image_count(requested: u32, minimum: u32, maximum: u32) -> u32 {
    let upper = if maximum == 0 {
        u32::MAX
    } else if maximum < minimum {
        minimum
    } else {
        maximum
    };
    let requested = if requested < minimum {
        minimum
    } else {
        requested
    };
    if requested > upper {
        upper
    } else {
        requested
    }
}

pub(super) const fn image_count_for_latency(frame_latency: u32) -> u32 {
    if frame_latency == u32::MAX {
        u32::MAX
    } else {
        frame_latency + 1
    }
}

pub(super) const fn select_extent(
    capabilities: vk::SurfaceCapabilitiesKHR,
    requested: vk::Extent2D,
) -> vk::Extent2D {
    if capabilities.current_extent.width != u32::MAX {
        capabilities.current_extent
    } else {
        vk::Extent2D {
            width: clamp_dimension(
                requested.width,
                capabilities.min_image_extent.width,
                capabilities.max_image_extent.width,
            ),
            height: clamp_dimension(
                requested.height,
                capabilities.min_image_extent.height,
                capabilities.max_image_extent.height,
            ),
        }
    }
}

const fn clamp_dimension(requested: u32, minimum: u32, maximum: u32) -> u32 {
    if requested < minimum {
        minimum
    } else if requested > maximum {
        maximum
    } else {
        requested
    }
}

pub(super) fn acquired_image(result: Result<(u32, bool), vk::Result>) -> RhiResult<(u32, bool)> {
    result.map_err(|error| surface_error("failed to acquire a Vulkan surface image", error))
}

const ALPHA_MODES: [(vk::CompositeAlphaFlagsKHR, CompositeAlphaMode); 4] = [
    (
        vk::CompositeAlphaFlagsKHR::OPAQUE,
        CompositeAlphaMode::Opaque,
    ),
    (
        vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED,
        CompositeAlphaMode::Premultiplied,
    ),
    (
        vk::CompositeAlphaFlagsKHR::POST_MULTIPLIED,
        CompositeAlphaMode::PostMultiplied,
    ),
    (
        vk::CompositeAlphaFlagsKHR::INHERIT,
        CompositeAlphaMode::Inherit,
    ),
];

const SURFACE_USAGES: [(TextureUsages, vk::ImageUsageFlags); 5] = [
    (TextureUsages::COPY_SRC, vk::ImageUsageFlags::TRANSFER_SRC),
    (TextureUsages::COPY_DST, vk::ImageUsageFlags::TRANSFER_DST),
    (TextureUsages::TEXTURE_BINDING, vk::ImageUsageFlags::SAMPLED),
    (TextureUsages::STORAGE_BINDING, vk::ImageUsageFlags::STORAGE),
    (
        TextureUsages::RENDER_ATTACHMENT,
        vk::ImageUsageFlags::COLOR_ATTACHMENT,
    ),
];

#[cfg(test)]
#[path = "../tests/vulkan/surface_mappings/mod.rs"]
mod tests;
