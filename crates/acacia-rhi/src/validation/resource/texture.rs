use std::collections::HashSet;

use crate::{
    GraphicsCapabilities, MemoryIntent, RhiError, RhiResult, TextureDescriptor, TextureDimension, TextureFormat,
    TextureFormatFeatures, TextureUsages,
};

use super::super::common::invalid_descriptor;

pub fn validate_texture_descriptor(
    descriptor: &TextureDescriptor,
    capabilities: &GraphicsCapabilities,
) -> RhiResult<()> {
    if descriptor.size.width == 0
        || descriptor.size.height == 0
        || descriptor.size.depth_or_array_layers == 0
        || descriptor.mip_level_count == 0
        || descriptor.sample_count == 0
        || descriptor.usage.is_empty()
    {
        return Err(invalid_descriptor(
            "texture",
            "extent, mip count, sample count, and usage must be nonzero",
        ));
    }
    let limits = &capabilities.limits;
    match descriptor.dimension {
        TextureDimension::D1 => {
            if descriptor.size.height != 1 || descriptor.size.depth_or_array_layers != 1 {
                return Err(invalid_descriptor(
                    "texture",
                    "extent is invalid for the texture dimension or device limits",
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
    if descriptor.mip_level_count > maximum_mips || (descriptor.sample_count > 1 && descriptor.mip_level_count != 1) {
        return Err(invalid_descriptor("texture", "mip level count is invalid"));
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
            "multisampled textures must be single-layer 2D render attachments without copy or storage usage",
        ));
    }
    let format = capabilities
        .formats
        .iter()
        .find(|value| value.format == descriptor.format)
        .ok_or_else(|| invalid_descriptor("texture", "format is not reported by the device"))?;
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
        _ => {
            return Err(invalid_descriptor("texture", "sample count is unsupported"));
        }
    };
    if sample_feature.is_some_and(|feature| !format.features.contains(feature)) {
        return Err(invalid_descriptor(
            "texture",
            "format does not support the requested sample count",
        ));
    }
    let (width_multiple, height_multiple) = descriptor.format.block_dimensions();
    if !descriptor.size.width.is_multiple_of(width_multiple) || !descriptor.size.height.is_multiple_of(height_multiple)
    {
        return Err(invalid_descriptor(
            "texture",
            "texture dimensions do not satisfy the format block-size requirements",
        ));
    }
    if descriptor.format.is_compressed() && descriptor.dimension == TextureDimension::D3 {
        return Err(invalid_descriptor(
            "texture",
            "compressed 3D textures require sliced-3D features outside the RHI contract",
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
            "multi-planar textures must be even-sized 2D images of one layer, mip and sample, without view formats",
        ));
    }
    let mut view_formats = HashSet::with_capacity(descriptor.view_formats.len());
    if descriptor.view_formats.iter().any(|format| {
        !view_formats.insert(*format)
            || !is_view_format_compatible(descriptor.format, *format)
            || !capabilities.formats.iter().any(|supported| supported.format == *format)
    }) {
        return Err(invalid_descriptor(
            "texture",
            "view formats must be sRGB variants of the texture format",
        ));
    }
    if descriptor.memory == MemoryIntent::TransientAttachment && descriptor.usage != TextureUsages::RENDER_ATTACHMENT {
        return Err(invalid_descriptor(
            "texture",
            "transient attachments may only use RENDER_ATTACHMENT",
        ));
    }
    Ok(())
}

fn is_view_format_compatible(source: TextureFormat, alternate: TextureFormat) -> bool {
    source != alternate && source.view_family() == alternate.view_family()
}
