use acacia_rhi::{
    RhiError, RhiResult, TextureAspect, TextureDescriptor, TextureDimension, TextureFormat, TextureUsages,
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
        .extent(mappings::image_extent(descriptor.dimension, descriptor.size))
        .mip_levels(descriptor.mip_level_count)
        .array_layers(mappings::image_array_layers(
            descriptor.dimension,
            descriptor.size.depth_or_array_layers,
        ))
        .samples(mappings::sample_count(descriptor.sample_count))
        .tiling(vk::ImageTiling::OPTIMAL)
        .usage(mappings::image_usage(descriptor.usage, descriptor.format, transient))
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
        return Err(invalid("extent exceeds the exact Vulkan image-format limits"));
    }
    if create_info.mip_levels > properties.max_mip_levels {
        return Err(invalid("mip count exceeds the exact Vulkan image-format limit"));
    }
    if create_info.array_layers > properties.max_array_layers {
        return Err(invalid("array layers exceed the exact Vulkan image-format limit"));
    }
    if !properties.sample_counts.contains(create_info.samples) {
        return Err(invalid("sample count is unsupported for the exact Vulkan image tuple"));
    }
    if properties.max_resource_size == 0 {
        return Err(invalid(
            "the exact Vulkan image tuple reports a zero resource-size limit",
        ));
    }
    if minimum_resource_size(descriptor, create_info.format)? > properties.max_resource_size {
        return Err(invalid("texture data exceeds the exact Vulkan resource-size limit"));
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

fn minimum_resource_size(descriptor: &TextureDescriptor, native_format: vk::Format) -> RhiResult<vk::DeviceSize> {
    if descriptor.format.is_multi_planar() {
        // Validation keeps a multi-planar texture to one level and one layer,
        // so it holds each plane's texels at that plane's own extent.
        return [TextureAspect::Plane0, TextureAspect::Plane1]
            .into_iter()
            .try_fold(0_u64, |total, aspect| {
                let bytes = descriptor
                    .format
                    .block_copy_size(aspect)
                    .ok_or_else(|| invalid("texture plane has no Vulkan resource-size footprint"))?;
                let (across, down) = descriptor.format.plane_subsampling(aspect);
                let texels = u64::from(descriptor.size.width.div_ceil(across))
                    * u64::from(descriptor.size.height.div_ceil(down));
                texels
                    .checked_mul(u64::from(bytes))
                    .and_then(|plane| total.checked_add(plane))
                    .ok_or_else(|| invalid("texture resource size overflowed"))
            });
    }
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
            TextureDimension::D2 | TextureDimension::D3 => mip(descriptor.size.height).div_ceil(block_height),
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

pub(super) fn validate_resource_size(allocation_size: vk::DeviceSize, maximum: vk::DeviceSize) -> RhiResult<()> {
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
#[path = "../tests/vulkan/image/mod.rs"]
mod tests;
