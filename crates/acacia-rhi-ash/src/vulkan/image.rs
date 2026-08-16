use acacia_rhi::{
    RhiError, RhiResult, TextureAspect, TextureDescriptor, TextureDimension, TextureFormat,
    TextureUsages,
};
use ash::vk;

use super::mappings;

pub(super) fn create_info(
    descriptor: &TextureDescriptor,
    format: vk::Format,
    transient: bool,
) -> vk::ImageCreateInfo<'static> {
    vk::ImageCreateInfo::default()
        .flags(mappings::image_flags(descriptor))
        .image_type(mappings::image_type(descriptor.dimension))
        .format(format)
        .extent(mappings::image_extent(
            descriptor.dimension,
            descriptor.size,
        ))
        .mip_levels(descriptor.mip_level_count)
        .array_layers(mappings::image_array_layers(
            descriptor.dimension,
            descriptor.size.depth_or_array_layers,
        ))
        .samples(mappings::sample_count(descriptor.sample_count))
        .tiling(vk::ImageTiling::OPTIMAL)
        .usage(mappings::image_usage(
            descriptor.usage,
            descriptor.format,
            transient,
        ))
        .sharing_mode(vk::SharingMode::EXCLUSIVE)
        .initial_layout(vk::ImageLayout::UNDEFINED)
}

pub(super) fn validate_format_properties(
    descriptor: &TextureDescriptor,
    create_info: &vk::ImageCreateInfo<'_>,
    properties: vk::ImageFormatProperties,
    limits: &vk::PhysicalDeviceLimits,
) -> RhiResult<()> {
    let extent = create_info.extent;
    if extent.width > properties.max_extent.width
        || extent.height > properties.max_extent.height
        || extent.depth > properties.max_extent.depth
    {
        return Err(invalid(
            "extent exceeds the exact Vulkan image-format limits",
        ));
    }
    if create_info.mip_levels > properties.max_mip_levels {
        return Err(invalid(
            "mip count exceeds the exact Vulkan image-format limit",
        ));
    }
    if create_info.array_layers > properties.max_array_layers {
        return Err(invalid(
            "array layers exceed the exact Vulkan image-format limit",
        ));
    }
    if !properties.sample_counts.contains(create_info.samples) {
        return Err(invalid(
            "sample count is unsupported for the exact Vulkan image tuple",
        ));
    }
    if properties.max_resource_size == 0 {
        return Err(invalid(
            "the exact Vulkan image tuple reports a zero resource-size limit",
        ));
    }
    if minimum_resource_size(descriptor, create_info.format)? > properties.max_resource_size {
        return Err(invalid(
            "texture data exceeds the exact Vulkan resource-size limit",
        ));
    }
    if descriptor.usage.contains(TextureUsages::RENDER_ATTACHMENT) {
        let mut framebuffer_samples = if descriptor.format.has_depth_aspect() {
            limits.framebuffer_depth_sample_counts
        } else if descriptor.format.has_stencil_aspect() {
            limits.framebuffer_stencil_sample_counts
        } else {
            limits.framebuffer_color_sample_counts
        };
        if descriptor.format.has_stencil_aspect() {
            framebuffer_samples &= limits.framebuffer_stencil_sample_counts;
        }
        if extent.width > limits.max_framebuffer_width
            || extent.height > limits.max_framebuffer_height
            || create_info.array_layers > limits.max_framebuffer_layers
            || !framebuffer_samples.contains(create_info.samples)
        {
            return Err(invalid("texture exceeds Vulkan framebuffer limits"));
        }
    }
    Ok(())
}

fn minimum_resource_size(
    descriptor: &TextureDescriptor,
    native_format: vk::Format,
) -> RhiResult<vk::DeviceSize> {
    let bytes_per_block = match descriptor.format {
        TextureFormat::Depth24Plus => 4,
        TextureFormat::Depth24PlusStencil8 => {
            if native_format == vk::Format::D32_SFLOAT_S8_UINT {
                8
            } else {
                4
            }
        }
        TextureFormat::Depth32FloatStencil8 => 8,
        format => format
            .block_copy_size(TextureAspect::All)
            .ok_or_else(|| invalid("texture format has no Vulkan resource-size footprint"))?,
    };
    let (block_width, block_height) = descriptor.format.block_dimensions();
    let mut total = 0_u64;
    for level in 0..descriptor.mip_level_count {
        let mip = |value: u32| value.checked_shr(level).unwrap_or(0).max(1);
        let width_blocks = mip(descriptor.size.width).div_ceil(block_width);
        let height_blocks = match descriptor.dimension {
            TextureDimension::D1 => 1,
            TextureDimension::D2 | TextureDimension::D3 => {
                mip(descriptor.size.height).div_ceil(block_height)
            }
        };
        let layers_or_depth = match descriptor.dimension {
            TextureDimension::D3 => mip(descriptor.size.depth_or_array_layers),
            TextureDimension::D1 | TextureDimension::D2 => descriptor.size.depth_or_array_layers,
        };
        let mip_size = u64::from(width_blocks)
            .checked_mul(u64::from(height_blocks))
            .and_then(|value| value.checked_mul(u64::from(layers_or_depth)))
            .and_then(|value| value.checked_mul(u64::from(bytes_per_block)))
            .and_then(|value| value.checked_mul(u64::from(descriptor.sample_count)))
            .ok_or_else(|| invalid("texture resource size overflowed"))?;
        total = total
            .checked_add(mip_size)
            .ok_or_else(|| invalid("texture resource size overflowed"))?;
    }
    Ok(total)
}

pub(super) fn validate_resource_size(
    allocation_size: vk::DeviceSize,
    maximum: vk::DeviceSize,
) -> RhiResult<()> {
    if allocation_size > maximum {
        return Err(invalid(
            "image memory requirements exceed the exact Vulkan resource-size limit",
        ));
    }
    Ok(())
}

fn invalid(reason: &'static str) -> RhiError {
    RhiError::InvalidDescriptor {
        object: "texture",
        reason: reason.to_string(),
    }
}

#[cfg(test)]
mod tests {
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

        assert!(
            validate_format_properties(&descriptor, &create_info, properties(), &limits()).is_ok()
        );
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

        assert!(
            validate_format_properties(&descriptor, &create_info, too_small, &limits()).is_err()
        );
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

        assert!(validate_format_properties(
            &descriptor,
            &create_info,
            properties(),
            &framebuffer_limits
        )
        .is_err());

        let framebuffer_samples = vk::PhysicalDeviceLimits {
            max_framebuffer_width: 8,
            max_framebuffer_height: 4,
            max_framebuffer_layers: 2,
            framebuffer_color_sample_counts: vk::SampleCountFlags::TYPE_2,
            ..Default::default()
        };
        assert!(validate_format_properties(
            &descriptor,
            &create_info,
            properties(),
            &framebuffer_samples
        )
        .is_err());
    }
}
