use acacia_rhi::{AstcBlock, RhiError, RhiResult, TextureAspect, TextureFormat};

pub(super) fn block_info(format: TextureFormat) -> (u32, u32, u32) {
    use TextureFormat::*;
    match format {
        Bc1RgbaUnorm | Bc1RgbaUnormSrgb | Bc4RUnorm | Bc4RSnorm => (4, 4, 8),
        Bc2RgbaUnorm | Bc2RgbaUnormSrgb | Bc3RgbaUnorm | Bc3RgbaUnormSrgb | Bc5RgUnorm
        | Bc5RgSnorm | Bc6hRgbUfloat | Bc6hRgbFloat | Bc7RgbaUnorm | Bc7RgbaUnormSrgb => (4, 4, 16),
        Etc2Rgb8Unorm | Etc2Rgb8UnormSrgb | Etc2Rgb8A1Unorm | Etc2Rgb8A1UnormSrgb | EacR11Unorm
        | EacR11Snorm => (4, 4, 8),
        Etc2Rgba8Unorm | Etc2Rgba8UnormSrgb | EacRg11Unorm | EacRg11Snorm => (4, 4, 16),
        Astc { block, .. } => {
            let (width, height) = match block {
                AstcBlock::B4x4 => (4, 4),
                AstcBlock::B5x4 => (5, 4),
                AstcBlock::B5x5 => (5, 5),
                AstcBlock::B6x5 => (6, 5),
                AstcBlock::B6x6 => (6, 6),
                AstcBlock::B8x5 => (8, 5),
                AstcBlock::B8x6 => (8, 6),
                AstcBlock::B8x8 => (8, 8),
                AstcBlock::B10x5 => (10, 5),
                AstcBlock::B10x6 => (10, 6),
                AstcBlock::B10x8 => (10, 8),
                AstcBlock::B10x10 => (10, 10),
                AstcBlock::B12x10 => (12, 10),
                AstcBlock::B12x12 => (12, 12),
            };
            (width, height, 16)
        }
        R8Unorm | R8Snorm | R8Uint | R8Sint | Stencil8 => (1, 1, 1),
        R16Uint | R16Sint | R16Unorm | R16Snorm | R16Float | Rg8Unorm | Rg8Snorm | Rg8Uint
        | Rg8Sint | Depth16Unorm => (1, 1, 2),
        R32Uint | R32Sint | R32Float | Rg16Uint | Rg16Sint | Rg16Unorm | Rg16Snorm | Rg16Float
        | Rgba8Unorm | Rgba8UnormSrgb | Rgba8Snorm | Rgba8Uint | Rgba8Sint | Bgra8Unorm
        | Bgra8UnormSrgb | Rgb10a2Uint | Rgb10a2Unorm | Rg11b10Ufloat | Depth24Plus
        | Depth32Float => (1, 1, 4),
        Rg32Uint | Rg32Sint | Rg32Float | Rgba16Uint | Rgba16Sint | Rgba16Unorm | Rgba16Snorm
        | Rgba16Float | Depth24PlusStencil8 | Depth32FloatStencil8 => (1, 1, 8),
        Rgba32Uint | Rgba32Sint | Rgba32Float => (1, 1, 16),
    }
}

pub(super) fn copy_block_info(
    format: TextureFormat,
    aspect: TextureAspect,
) -> RhiResult<(u32, u32, u32)> {
    if !copy_aspect_is_compatible(format, aspect) {
        return Err(RhiError::InvalidDescriptor {
            object: "texture copy",
            reason: "copy aspect is incompatible with the texture format".to_string(),
        });
    }
    let bytes_per_block =
        format
            .block_copy_size(aspect)
            .ok_or_else(|| RhiError::InvalidDescriptor {
                object: "texture copy",
                reason: "texture format aspect has no portable copy footprint".to_string(),
            })?;
    let (block_width, block_height, _) = block_info(format);
    Ok((block_width, block_height, bytes_per_block))
}

pub(super) fn copy_aspect_is_compatible(format: TextureFormat, aspect: TextureAspect) -> bool {
    match format {
        TextureFormat::Depth24PlusStencil8 | TextureFormat::Depth32FloatStencil8 => {
            matches!(
                aspect,
                TextureAspect::DepthOnly | TextureAspect::StencilOnly
            )
        }
        TextureFormat::Depth16Unorm | TextureFormat::Depth24Plus | TextureFormat::Depth32Float => {
            matches!(aspect, TextureAspect::All | TextureAspect::DepthOnly)
        }
        TextureFormat::Stencil8 => {
            matches!(aspect, TextureAspect::All | TextureAspect::StencilOnly)
        }
        _ => aspect == TextureAspect::All,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn block_rows_use_ceil_division() {
        assert_eq!(block_info(TextureFormat::Bc1RgbaUnorm), (4, 4, 8));
        assert_eq!(7u32.div_ceil(block_info(TextureFormat::Bc1RgbaUnorm).0), 2);
    }

    #[test]
    fn combined_depth_stencil_buffer_copies_select_one_plane() {
        assert!(!copy_aspect_is_compatible(
            TextureFormat::Depth32FloatStencil8,
            TextureAspect::All,
        ));
        assert!(copy_aspect_is_compatible(
            TextureFormat::Depth32FloatStencil8,
            TextureAspect::StencilOnly,
        ));
    }

    #[test]
    fn depth24plus_copy_footprint_regression_is_rejected() {
        // Old wgpu rejected depth24plus copies without a block size; old Metal reported a four-byte depth footprint and allowed them.
        assert!(copy_block_info(TextureFormat::Depth24Plus, TextureAspect::All).is_err());
        assert!(copy_block_info(TextureFormat::Depth24Plus, TextureAspect::DepthOnly).is_err());
        assert!(
            copy_block_info(TextureFormat::Depth24PlusStencil8, TextureAspect::DepthOnly,).is_err()
        );
        assert_eq!(
            copy_block_info(
                TextureFormat::Depth24PlusStencil8,
                TextureAspect::StencilOnly,
            )
            .expect("the stencil aspect has a portable one-byte copy footprint"),
            (1, 1, 1),
        );
    }
}
