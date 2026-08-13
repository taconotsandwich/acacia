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
mod tests {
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
}
