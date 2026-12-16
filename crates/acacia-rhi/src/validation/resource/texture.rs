use std::collections::HashSet;

use crate::{
    DescriptorValidationError, GraphicsCapabilities, MemoryIntent, RhiError, RhiResult, TextureDescriptor,
    TextureDimension, TextureFormat, TextureFormatFeatures, TextureUsages,
};

use super::super::common::invalid_descriptor;

pub fn validate_texture_descriptor(
    descriptor: &TextureDescriptor,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    if descriptor.size.width == 0 || descriptor.size.height == 0 || descriptor.size.depth_or_array_layers == 0 {
        return Err(invalid_descriptor(
            "texture",
            DescriptorValidationError::ZeroTextureExtent { size: descriptor.size },
        ));
    }
    if descriptor.mip_level_count == 0 {
        return Err(invalid_descriptor(
            "texture",
            DescriptorValidationError::ZeroTextureMipLevelCount,
        ));
    }
    if descriptor.sample_count == 0 {
        return Err(invalid_descriptor(
            "texture",
            DescriptorValidationError::ZeroTextureSampleCount,
        ));
    }
    if descriptor.usage.is_empty() {
        return Err(invalid_descriptor(
            "texture",
            DescriptorValidationError::EmptyTextureUsage,
        ));
    }
    let limits = &capabilities.limits;
    match descriptor.dimension {
        TextureDimension::D1 => {
            if descriptor.size.height != 1 || descriptor.size.depth_or_array_layers != 1 {
                return Err(invalid_descriptor(
                    "texture",
                    DescriptorValidationError::InvalidTextureExtentForDimension {
                        dimension: descriptor.dimension,
                        size: descriptor.size,
                    },
                ));
            }
            if descriptor.size.width > limits.max_texture_dimension_1d {
                return Err(RhiError::LimitExceeded {
                    name: "max_texture_dimension_1d",
                    required: u64::from(descriptor.size.width),
                    supported: u64::from(limits.max_texture_dimension_1d),
                });
            }
        }
        TextureDimension::D2 => {
            let required_dimension = descriptor.size.width.max(descriptor.size.height);
            if required_dimension > limits.max_texture_dimension_2d {
                return Err(RhiError::LimitExceeded {
                    name: "max_texture_dimension_2d",
                    required: u64::from(required_dimension),
                    supported: u64::from(limits.max_texture_dimension_2d),
                });
            }
            if descriptor.size.depth_or_array_layers > limits.max_texture_array_layers {
                return Err(RhiError::LimitExceeded {
                    name: "max_texture_array_layers",
                    required: u64::from(descriptor.size.depth_or_array_layers),
                    supported: u64::from(limits.max_texture_array_layers),
                });
            }
        }
        TextureDimension::D3 => {
            let required_dimension = descriptor
                .size
                .width
                .max(descriptor.size.height)
                .max(descriptor.size.depth_or_array_layers);
            if required_dimension > limits.max_texture_dimension_3d {
                return Err(RhiError::LimitExceeded {
                    name: "max_texture_dimension_3d",
                    required: u64::from(required_dimension),
                    supported: u64::from(limits.max_texture_dimension_3d),
                });
            }
        }
    }
    let maximum_dimension =
        descriptor
            .size
            .width
            .max(descriptor.size.height)
            .max(if descriptor.dimension == TextureDimension::D3 {
                descriptor.size.depth_or_array_layers
            } else {
                1
            });
    let maximum_mips = u32::BITS - maximum_dimension.leading_zeros();
    if descriptor.mip_level_count > maximum_mips {
        return Err(invalid_descriptor(
            "texture",
            DescriptorValidationError::TextureMipLevelCountExceedsMaximum {
                mip_level_count: descriptor.mip_level_count,
                maximum: maximum_mips,
            },
        ));
    }
    if descriptor.sample_count > 1 && descriptor.mip_level_count != 1 {
        return Err(invalid_descriptor(
            "texture",
            DescriptorValidationError::MultisampledTextureMultipleMips {
                sample_count: descriptor.sample_count,
                mip_level_count: descriptor.mip_level_count,
            },
        ));
    }
    if descriptor.sample_count > 1
        && (descriptor.dimension != TextureDimension::D2
            || descriptor.size.depth_or_array_layers != 1
            || descriptor
                .usage
                .intersects(TextureUsages::COPY_SRC | TextureUsages::COPY_DST | TextureUsages::STORAGE_BINDING)
            || !descriptor.usage.contains(TextureUsages::RENDER_ATTACHMENT))
    {
        return Err(invalid_descriptor(
            "texture",
            DescriptorValidationError::InvalidMultisampledTexture {
                sample_count: descriptor.sample_count,
                dimension: descriptor.dimension,
                layers: descriptor.size.depth_or_array_layers,
                usage: descriptor.usage,
            },
        ));
    }
    let format = capabilities
        .formats
        .iter()
        .find(|value| value.format == descriptor.format)
        .ok_or(invalid_descriptor(
            "texture",
            DescriptorValidationError::FormatUnavailable {
                format: descriptor.format,
            },
        ))?;
    if !format.allowed_usages.contains(descriptor.usage) {
        return Err(RhiError::UsageMismatch {
            reason: crate::UsageMismatchError::FormatUnsupportedUsage {
                format: descriptor.format,
                requested: descriptor.usage,
                allowed: format.allowed_usages,
            },
        });
    }
    let sample_feature = match descriptor.sample_count {
        1 => None,
        2 => Some(TextureFormatFeatures::MULTISAMPLE_X2),
        4 => Some(TextureFormatFeatures::MULTISAMPLE_X4),
        8 => Some(TextureFormatFeatures::MULTISAMPLE_X8),
        16 => Some(TextureFormatFeatures::MULTISAMPLE_X16),
        sample_count => {
            return Err(invalid_descriptor(
                "texture",
                DescriptorValidationError::UnsupportedSampleCount { sample_count },
            ));
        }
    };
    if sample_feature.is_some_and(|feature| !format.features.contains(feature)) {
        return Err(invalid_descriptor(
            "texture",
            DescriptorValidationError::FormatUnsupportedSampleCount {
                format: descriptor.format,
                sample_count: descriptor.sample_count,
            },
        ));
    }
    let (width_multiple, height_multiple) = descriptor.format.block_dimensions();
    if !descriptor.size.width.is_multiple_of(width_multiple) || !descriptor.size.height.is_multiple_of(height_multiple)
    {
        return Err(invalid_descriptor(
            "texture",
            DescriptorValidationError::TextureExtentNotBlockAligned {
                format: descriptor.format,
                width: descriptor.size.width,
                height: descriptor.size.height,
                block_width: width_multiple,
                block_height: height_multiple,
            },
        ));
    }
    if descriptor.format.is_compressed() && descriptor.dimension == TextureDimension::D3 {
        return Err(invalid_descriptor(
            "texture",
            DescriptorValidationError::Compressed3dTextureUnsupported {
                format: descriptor.format,
            },
        ));
    }
    // A video frame is one picture. Even extents keep the half-size chroma
    // plane whole, and a plane is only ever viewed as its own format, so
    // alternate view formats have nothing to name.
    if descriptor.format.is_multi_planar()
        && (descriptor.dimension != TextureDimension::D2
            || descriptor.size.depth_or_array_layers != 1
            || descriptor.mip_level_count != 1
            || descriptor.sample_count != 1
            || !descriptor.size.width.is_multiple_of(2)
            || !descriptor.size.height.is_multiple_of(2)
            || !descriptor.view_formats.is_empty())
    {
        return Err(invalid_descriptor(
            "texture",
            DescriptorValidationError::InvalidMultiPlanarTexture {
                format: descriptor.format,
                dimension: descriptor.dimension,
                size: descriptor.size,
                mip_level_count: descriptor.mip_level_count,
                sample_count: descriptor.sample_count,
            },
        ));
    }
    let mut view_formats = HashSet::with_capacity(descriptor.view_formats.len());
    for &view_format in &descriptor.view_formats {
        if !view_formats.insert(view_format) {
            return Err(invalid_descriptor(
                "texture",
                DescriptorValidationError::DuplicateViewFormat { format: view_format },
            ));
        }
        if !is_view_format_compatible(descriptor.format, view_format) {
            return Err(invalid_descriptor(
                "texture",
                DescriptorValidationError::IncompatibleViewFormat {
                    texture_format: descriptor.format,
                    view_format,
                },
            ));
        }
        if !capabilities
            .formats
            .iter()
            .any(|supported| supported.format == view_format)
        {
            return Err(invalid_descriptor(
                "texture",
                DescriptorValidationError::FormatUnavailable { format: view_format },
            ));
        }
    }
    if descriptor.memory == MemoryIntent::TransientAttachment && descriptor.usage != TextureUsages::RENDER_ATTACHMENT {
        return Err(invalid_descriptor(
            "texture",
            DescriptorValidationError::TransientAttachmentInvalidUsage {
                usage: descriptor.usage,
            },
        ));
    }
    Ok(())
}

fn is_view_format_compatible(source: TextureFormat, alternate: TextureFormat) -> bool {
    source != alternate && source.view_family() == alternate.view_family()
}
