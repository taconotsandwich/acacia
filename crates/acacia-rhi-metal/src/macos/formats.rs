use acacia_rhi::{
    AstcBlock, AstcChannel, TextureFormat, TextureFormatCapabilities, TextureFormatFeatures,
    TextureUsages,
};
use objc2_metal::{MTLPixelFormat, MTLReadWriteTextureTier};

pub(crate) fn metal_pixel_format(format: TextureFormat) -> MTLPixelFormat {
    match format {
        TextureFormat::R8Unorm => MTLPixelFormat::R8Unorm,
        TextureFormat::R8Snorm => MTLPixelFormat::R8Snorm,
        TextureFormat::R8Uint => MTLPixelFormat::R8Uint,
        TextureFormat::R8Sint => MTLPixelFormat::R8Sint,
        TextureFormat::R16Uint => MTLPixelFormat::R16Uint,
        TextureFormat::R16Sint => MTLPixelFormat::R16Sint,
        TextureFormat::R16Unorm => MTLPixelFormat::R16Unorm,
        TextureFormat::R16Snorm => MTLPixelFormat::R16Snorm,
        TextureFormat::R16Float => MTLPixelFormat::R16Float,
        TextureFormat::Rg8Unorm => MTLPixelFormat::RG8Unorm,
        TextureFormat::Rg8Snorm => MTLPixelFormat::RG8Snorm,
        TextureFormat::Rg8Uint => MTLPixelFormat::RG8Uint,
        TextureFormat::Rg8Sint => MTLPixelFormat::RG8Sint,
        TextureFormat::R32Uint => MTLPixelFormat::R32Uint,
        TextureFormat::R32Sint => MTLPixelFormat::R32Sint,
        TextureFormat::R32Float => MTLPixelFormat::R32Float,
        TextureFormat::Rg16Uint => MTLPixelFormat::RG16Uint,
        TextureFormat::Rg16Sint => MTLPixelFormat::RG16Sint,
        TextureFormat::Rg16Unorm => MTLPixelFormat::RG16Unorm,
        TextureFormat::Rg16Snorm => MTLPixelFormat::RG16Snorm,
        TextureFormat::Rg16Float => MTLPixelFormat::RG16Float,
        TextureFormat::Rgba8Unorm => MTLPixelFormat::RGBA8Unorm,
        TextureFormat::Rgba8UnormSrgb => MTLPixelFormat::RGBA8Unorm_sRGB,
        TextureFormat::Rgba8Snorm => MTLPixelFormat::RGBA8Snorm,
        TextureFormat::Rgba8Uint => MTLPixelFormat::RGBA8Uint,
        TextureFormat::Rgba8Sint => MTLPixelFormat::RGBA8Sint,
        TextureFormat::Bgra8Unorm => MTLPixelFormat::BGRA8Unorm,
        TextureFormat::Bgra8UnormSrgb => MTLPixelFormat::BGRA8Unorm_sRGB,
        TextureFormat::Rgb10a2Uint => MTLPixelFormat::RGB10A2Uint,
        TextureFormat::Rgb10a2Unorm => MTLPixelFormat::RGB10A2Unorm,
        TextureFormat::Rg11b10Ufloat => MTLPixelFormat::RG11B10Float,
        TextureFormat::Rg32Uint => MTLPixelFormat::RG32Uint,
        TextureFormat::Rg32Sint => MTLPixelFormat::RG32Sint,
        TextureFormat::Rg32Float => MTLPixelFormat::RG32Float,
        TextureFormat::Rgba16Uint => MTLPixelFormat::RGBA16Uint,
        TextureFormat::Rgba16Sint => MTLPixelFormat::RGBA16Sint,
        TextureFormat::Rgba16Unorm => MTLPixelFormat::RGBA16Unorm,
        TextureFormat::Rgba16Snorm => MTLPixelFormat::RGBA16Snorm,
        TextureFormat::Rgba16Float => MTLPixelFormat::RGBA16Float,
        TextureFormat::Rgba32Uint => MTLPixelFormat::RGBA32Uint,
        TextureFormat::Rgba32Sint => MTLPixelFormat::RGBA32Sint,
        TextureFormat::Rgba32Float => MTLPixelFormat::RGBA32Float,
        TextureFormat::Stencil8 => MTLPixelFormat::Stencil8,
        TextureFormat::Depth16Unorm => MTLPixelFormat::Depth16Unorm,
        TextureFormat::Depth24Plus => MTLPixelFormat::Depth32Float,
        TextureFormat::Depth24PlusStencil8 | TextureFormat::Depth32FloatStencil8 => {
            MTLPixelFormat::Depth32Float_Stencil8
        }
        TextureFormat::Depth32Float => MTLPixelFormat::Depth32Float,
        TextureFormat::Bc1RgbaUnorm => MTLPixelFormat::BC1_RGBA,
        TextureFormat::Bc1RgbaUnormSrgb => MTLPixelFormat::BC1_RGBA_sRGB,
        TextureFormat::Bc2RgbaUnorm => MTLPixelFormat::BC2_RGBA,
        TextureFormat::Bc2RgbaUnormSrgb => MTLPixelFormat::BC2_RGBA_sRGB,
        TextureFormat::Bc3RgbaUnorm => MTLPixelFormat::BC3_RGBA,
        TextureFormat::Bc3RgbaUnormSrgb => MTLPixelFormat::BC3_RGBA_sRGB,
        TextureFormat::Bc4RUnorm => MTLPixelFormat::BC4_RUnorm,
        TextureFormat::Bc4RSnorm => MTLPixelFormat::BC4_RSnorm,
        TextureFormat::Bc5RgUnorm => MTLPixelFormat::BC5_RGUnorm,
        TextureFormat::Bc5RgSnorm => MTLPixelFormat::BC5_RGSnorm,
        TextureFormat::Bc6hRgbUfloat => MTLPixelFormat::BC6H_RGBUfloat,
        TextureFormat::Bc6hRgbFloat => MTLPixelFormat::BC6H_RGBFloat,
        TextureFormat::Bc7RgbaUnorm => MTLPixelFormat::BC7_RGBAUnorm,
        TextureFormat::Bc7RgbaUnormSrgb => MTLPixelFormat::BC7_RGBAUnorm_sRGB,
        TextureFormat::Etc2Rgb8Unorm => MTLPixelFormat::ETC2_RGB8,
        TextureFormat::Etc2Rgb8UnormSrgb => MTLPixelFormat::ETC2_RGB8_sRGB,
        TextureFormat::Etc2Rgb8A1Unorm => MTLPixelFormat::ETC2_RGB8A1,
        TextureFormat::Etc2Rgb8A1UnormSrgb => MTLPixelFormat::ETC2_RGB8A1_sRGB,
        TextureFormat::Etc2Rgba8Unorm => MTLPixelFormat::EAC_RGBA8,
        TextureFormat::Etc2Rgba8UnormSrgb => MTLPixelFormat::EAC_RGBA8_sRGB,
        TextureFormat::EacR11Unorm => MTLPixelFormat::EAC_R11Unorm,
        TextureFormat::EacR11Snorm => MTLPixelFormat::EAC_R11Snorm,
        TextureFormat::EacRg11Unorm => MTLPixelFormat::EAC_RG11Unorm,
        TextureFormat::EacRg11Snorm => MTLPixelFormat::EAC_RG11Snorm,
        TextureFormat::Astc { block, channel } => astc_format(block, channel),
    }
}

pub(crate) fn metal_view_pixel_format(
    format: TextureFormat,
    aspect: acacia_rhi::TextureAspect,
) -> MTLPixelFormat {
    match (format, aspect) {
        (
            TextureFormat::Depth24PlusStencil8 | TextureFormat::Depth32FloatStencil8,
            acacia_rhi::TextureAspect::StencilOnly,
        ) => MTLPixelFormat::X32_Stencil8,
        _ => metal_pixel_format(format),
    }
}

fn astc_format(block: AstcBlock, channel: AstcChannel) -> MTLPixelFormat {
    use AstcBlock as B;
    use AstcChannel as C;
    match (block, channel) {
        (B::B4x4, C::Unorm) => MTLPixelFormat::ASTC_4x4_LDR,
        (B::B5x4, C::Unorm) => MTLPixelFormat::ASTC_5x4_LDR,
        (B::B5x5, C::Unorm) => MTLPixelFormat::ASTC_5x5_LDR,
        (B::B6x5, C::Unorm) => MTLPixelFormat::ASTC_6x5_LDR,
        (B::B6x6, C::Unorm) => MTLPixelFormat::ASTC_6x6_LDR,
        (B::B8x5, C::Unorm) => MTLPixelFormat::ASTC_8x5_LDR,
        (B::B8x6, C::Unorm) => MTLPixelFormat::ASTC_8x6_LDR,
        (B::B8x8, C::Unorm) => MTLPixelFormat::ASTC_8x8_LDR,
        (B::B10x5, C::Unorm) => MTLPixelFormat::ASTC_10x5_LDR,
        (B::B10x6, C::Unorm) => MTLPixelFormat::ASTC_10x6_LDR,
        (B::B10x8, C::Unorm) => MTLPixelFormat::ASTC_10x8_LDR,
        (B::B10x10, C::Unorm) => MTLPixelFormat::ASTC_10x10_LDR,
        (B::B12x10, C::Unorm) => MTLPixelFormat::ASTC_12x10_LDR,
        (B::B12x12, C::Unorm) => MTLPixelFormat::ASTC_12x12_LDR,
        (block, C::UnormSrgb) => astc_srgb(block),
        (block, C::Hdr) => astc_hdr(block),
    }
}

fn astc_srgb(block: AstcBlock) -> MTLPixelFormat {
    match block {
        AstcBlock::B4x4 => MTLPixelFormat::ASTC_4x4_sRGB,
        AstcBlock::B5x4 => MTLPixelFormat::ASTC_5x4_sRGB,
        AstcBlock::B5x5 => MTLPixelFormat::ASTC_5x5_sRGB,
        AstcBlock::B6x5 => MTLPixelFormat::ASTC_6x5_sRGB,
        AstcBlock::B6x6 => MTLPixelFormat::ASTC_6x6_sRGB,
        AstcBlock::B8x5 => MTLPixelFormat::ASTC_8x5_sRGB,
        AstcBlock::B8x6 => MTLPixelFormat::ASTC_8x6_sRGB,
        AstcBlock::B8x8 => MTLPixelFormat::ASTC_8x8_sRGB,
        AstcBlock::B10x5 => MTLPixelFormat::ASTC_10x5_sRGB,
        AstcBlock::B10x6 => MTLPixelFormat::ASTC_10x6_sRGB,
        AstcBlock::B10x8 => MTLPixelFormat::ASTC_10x8_sRGB,
        AstcBlock::B10x10 => MTLPixelFormat::ASTC_10x10_sRGB,
        AstcBlock::B12x10 => MTLPixelFormat::ASTC_12x10_sRGB,
        AstcBlock::B12x12 => MTLPixelFormat::ASTC_12x12_sRGB,
    }
}

fn astc_hdr(block: AstcBlock) -> MTLPixelFormat {
    match block {
        AstcBlock::B4x4 => MTLPixelFormat::ASTC_4x4_HDR,
        AstcBlock::B5x4 => MTLPixelFormat::ASTC_5x4_HDR,
        AstcBlock::B5x5 => MTLPixelFormat::ASTC_5x5_HDR,
        AstcBlock::B6x5 => MTLPixelFormat::ASTC_6x5_HDR,
        AstcBlock::B6x6 => MTLPixelFormat::ASTC_6x6_HDR,
        AstcBlock::B8x5 => MTLPixelFormat::ASTC_8x5_HDR,
        AstcBlock::B8x6 => MTLPixelFormat::ASTC_8x6_HDR,
        AstcBlock::B8x8 => MTLPixelFormat::ASTC_8x8_HDR,
        AstcBlock::B10x5 => MTLPixelFormat::ASTC_10x5_HDR,
        AstcBlock::B10x6 => MTLPixelFormat::ASTC_10x6_HDR,
        AstcBlock::B10x8 => MTLPixelFormat::ASTC_10x8_HDR,
        AstcBlock::B10x10 => MTLPixelFormat::ASTC_10x10_HDR,
        AstcBlock::B12x10 => MTLPixelFormat::ASTC_12x10_HDR,
        AstcBlock::B12x12 => MTLPixelFormat::ASTC_12x12_HDR,
    }
}

pub(crate) fn format_capabilities(
    bc: bool,
    apple_family: bool,
    float32_filterable: bool,
    read_write_tier: MTLReadWriteTextureTier,
    sample_counts: &[u32],
) -> Vec<TextureFormatCapabilities> {
    all_formats()
        .into_iter()
        .filter(|format| (!is_bc(*format) || bc) && (!is_etc_or_astc(*format) || apple_family))
        .map(|format| format_capability(format, float32_filterable, read_write_tier, sample_counts))
        .collect()
}

fn format_capability(
    format: TextureFormat,
    float32_filterable: bool,
    read_write_tier: MTLReadWriteTextureTier,
    sample_counts: &[u32],
) -> TextureFormatCapabilities {
    let compressed = format.is_compressed();
    let depth = format.is_depth_stencil();
    let integer = is_integer(format);
    let mut allowed_usages = TextureUsages::COPY_SRC | TextureUsages::COPY_DST;
    let mut features = TextureFormatFeatures::empty();
    if compressed {
        allowed_usages |= TextureUsages::TEXTURE_BINDING;
        features |= TextureFormatFeatures::FILTERABLE | TextureFormatFeatures::COMPRESSED;
    } else if depth {
        allowed_usages |= TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT;
        if !matches!(format, TextureFormat::Stencil8) {
            features |= TextureFormatFeatures::FILTERABLE;
        }
    } else {
        allowed_usages |= TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT;
        if is_storage_writable(format) {
            allowed_usages |= TextureUsages::STORAGE_BINDING;
            features |= TextureFormatFeatures::STORAGE_READ_ONLY
                | TextureFormatFeatures::STORAGE_WRITE_ONLY;
            if supports_storage_read_write(format, read_write_tier) {
                features |= TextureFormatFeatures::STORAGE_READ_WRITE;
            }
        }
        if !integer {
            features |= TextureFormatFeatures::BLENDABLE;
            if float32_filterable
                || !matches!(
                    format,
                    TextureFormat::R32Float | TextureFormat::Rg32Float | TextureFormat::Rgba32Float
                )
            {
                features |= TextureFormatFeatures::FILTERABLE;
            }
        }
    }
    if !compressed {
        if sample_counts.contains(&2) {
            features |= TextureFormatFeatures::MULTISAMPLE_X2;
        }
        if sample_counts.contains(&4) {
            features |= TextureFormatFeatures::MULTISAMPLE_X4;
        }
        if sample_counts.contains(&8) {
            features |= TextureFormatFeatures::MULTISAMPLE_X8;
        }
        if sample_counts.contains(&16) {
            features |= TextureFormatFeatures::MULTISAMPLE_X16;
        }
        if !integer {
            features |= TextureFormatFeatures::MULTISAMPLE_RESOLVE;
        }
    }
    TextureFormatCapabilities {
        format,
        allowed_usages,
        features,
    }
}

fn is_storage_writable(format: TextureFormat) -> bool {
    matches!(
        format,
        TextureFormat::R32Uint
            | TextureFormat::R32Sint
            | TextureFormat::R32Float
            | TextureFormat::Rg32Uint
            | TextureFormat::Rg32Sint
            | TextureFormat::Rg32Float
            | TextureFormat::Rgba8Unorm
            | TextureFormat::Rgba8Uint
            | TextureFormat::Rgba8Sint
            | TextureFormat::Rgba16Uint
            | TextureFormat::Rgba16Sint
            | TextureFormat::Rgba16Float
            | TextureFormat::Rgba32Uint
            | TextureFormat::Rgba32Sint
            | TextureFormat::Rgba32Float
    )
}

fn supports_storage_read_write(format: TextureFormat, tier: MTLReadWriteTextureTier) -> bool {
    match tier {
        MTLReadWriteTextureTier::TierNone => false,
        MTLReadWriteTextureTier::Tier1 => matches!(
            format,
            TextureFormat::R32Uint | TextureFormat::R32Sint | TextureFormat::R32Float
        ),
        MTLReadWriteTextureTier::Tier2 => !matches!(
            format,
            TextureFormat::Rg32Uint | TextureFormat::Rg32Sint | TextureFormat::Rg32Float
        ),
        _ => false,
    }
}

fn all_formats() -> Vec<TextureFormat> {
    use TextureFormat as F;
    let mut formats = vec![
        F::R8Unorm,
        F::R8Snorm,
        F::R8Uint,
        F::R8Sint,
        F::R16Uint,
        F::R16Sint,
        F::R16Unorm,
        F::R16Snorm,
        F::R16Float,
        F::Rg8Unorm,
        F::Rg8Snorm,
        F::Rg8Uint,
        F::Rg8Sint,
        F::R32Uint,
        F::R32Sint,
        F::R32Float,
        F::Rg16Uint,
        F::Rg16Sint,
        F::Rg16Unorm,
        F::Rg16Snorm,
        F::Rg16Float,
        F::Rgba8Unorm,
        F::Rgba8UnormSrgb,
        F::Rgba8Snorm,
        F::Rgba8Uint,
        F::Rgba8Sint,
        F::Bgra8Unorm,
        F::Bgra8UnormSrgb,
        F::Rgb10a2Uint,
        F::Rgb10a2Unorm,
        F::Rg11b10Ufloat,
        F::Rg32Uint,
        F::Rg32Sint,
        F::Rg32Float,
        F::Rgba16Uint,
        F::Rgba16Sint,
        F::Rgba16Unorm,
        F::Rgba16Snorm,
        F::Rgba16Float,
        F::Rgba32Uint,
        F::Rgba32Sint,
        F::Rgba32Float,
        F::Stencil8,
        F::Depth16Unorm,
        F::Depth24Plus,
        F::Depth24PlusStencil8,
        F::Depth32Float,
        F::Depth32FloatStencil8,
        F::Bc1RgbaUnorm,
        F::Bc1RgbaUnormSrgb,
        F::Bc2RgbaUnorm,
        F::Bc2RgbaUnormSrgb,
        F::Bc3RgbaUnorm,
        F::Bc3RgbaUnormSrgb,
        F::Bc4RUnorm,
        F::Bc4RSnorm,
        F::Bc5RgUnorm,
        F::Bc5RgSnorm,
        F::Bc6hRgbUfloat,
        F::Bc6hRgbFloat,
        F::Bc7RgbaUnorm,
        F::Bc7RgbaUnormSrgb,
        F::Etc2Rgb8Unorm,
        F::Etc2Rgb8UnormSrgb,
        F::Etc2Rgb8A1Unorm,
        F::Etc2Rgb8A1UnormSrgb,
        F::Etc2Rgba8Unorm,
        F::Etc2Rgba8UnormSrgb,
        F::EacR11Unorm,
        F::EacR11Snorm,
        F::EacRg11Unorm,
        F::EacRg11Snorm,
    ];
    for block in [
        AstcBlock::B4x4,
        AstcBlock::B5x4,
        AstcBlock::B5x5,
        AstcBlock::B6x5,
        AstcBlock::B6x6,
        AstcBlock::B8x5,
        AstcBlock::B8x6,
        AstcBlock::B8x8,
        AstcBlock::B10x5,
        AstcBlock::B10x6,
        AstcBlock::B10x8,
        AstcBlock::B10x10,
        AstcBlock::B12x10,
        AstcBlock::B12x12,
    ] {
        for channel in [AstcChannel::Unorm, AstcChannel::UnormSrgb, AstcChannel::Hdr] {
            formats.push(F::Astc { block, channel });
        }
    }
    formats
}

fn is_integer(format: TextureFormat) -> bool {
    matches!(
        format,
        TextureFormat::R8Uint
            | TextureFormat::R8Sint
            | TextureFormat::R16Uint
            | TextureFormat::R16Sint
            | TextureFormat::Rg8Uint
            | TextureFormat::Rg8Sint
            | TextureFormat::R32Uint
            | TextureFormat::R32Sint
            | TextureFormat::Rg16Uint
            | TextureFormat::Rg16Sint
            | TextureFormat::Rgba8Uint
            | TextureFormat::Rgba8Sint
            | TextureFormat::Rgb10a2Uint
            | TextureFormat::Rg32Uint
            | TextureFormat::Rg32Sint
            | TextureFormat::Rgba16Uint
            | TextureFormat::Rgba16Sint
            | TextureFormat::Rgba32Uint
            | TextureFormat::Rgba32Sint
    )
}

fn is_bc(format: TextureFormat) -> bool {
    matches!(
        format,
        TextureFormat::Bc1RgbaUnorm
            | TextureFormat::Bc1RgbaUnormSrgb
            | TextureFormat::Bc2RgbaUnorm
            | TextureFormat::Bc2RgbaUnormSrgb
            | TextureFormat::Bc3RgbaUnorm
            | TextureFormat::Bc3RgbaUnormSrgb
            | TextureFormat::Bc4RUnorm
            | TextureFormat::Bc4RSnorm
            | TextureFormat::Bc5RgUnorm
            | TextureFormat::Bc5RgSnorm
            | TextureFormat::Bc6hRgbUfloat
            | TextureFormat::Bc6hRgbFloat
            | TextureFormat::Bc7RgbaUnorm
            | TextureFormat::Bc7RgbaUnormSrgb
    )
}

fn is_etc_or_astc(format: TextureFormat) -> bool {
    matches!(
        format,
        TextureFormat::Etc2Rgb8Unorm
            | TextureFormat::Etc2Rgb8UnormSrgb
            | TextureFormat::Etc2Rgb8A1Unorm
            | TextureFormat::Etc2Rgb8A1UnormSrgb
            | TextureFormat::Etc2Rgba8Unorm
            | TextureFormat::Etc2Rgba8UnormSrgb
            | TextureFormat::EacR11Unorm
            | TextureFormat::EacR11Snorm
            | TextureFormat::EacRg11Unorm
            | TextureFormat::EacRg11Snorm
            | TextureFormat::Astc { .. }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn representative_formats_map_exactly() {
        assert_eq!(
            metal_pixel_format(TextureFormat::Bgra8UnormSrgb),
            MTLPixelFormat::BGRA8Unorm_sRGB
        );
        assert_eq!(
            metal_pixel_format(TextureFormat::Depth24Plus),
            MTLPixelFormat::Depth32Float
        );
        assert_eq!(
            metal_pixel_format(TextureFormat::Astc {
                block: AstcBlock::B8x8,
                channel: AstcChannel::Hdr
            }),
            MTLPixelFormat::ASTC_8x8_HDR
        );
    }

    #[test]
    fn unsupported_compression_families_are_not_advertised() {
        let formats = format_capabilities(
            false,
            false,
            false,
            MTLReadWriteTextureTier::TierNone,
            &[1, 4],
        );
        assert!(!formats.iter().any(|value| value.format.is_compressed()));
        let rgba = formats
            .iter()
            .find(|value| value.format == TextureFormat::Rgba8Unorm)
            .unwrap();
        assert!(rgba
            .features
            .contains(TextureFormatFeatures::MULTISAMPLE_X4));
    }

    #[test]
    fn float32_filtering_probe_controls_only_float32_formats() {
        let formats =
            format_capabilities(false, false, false, MTLReadWriteTextureTier::TierNone, &[1]);
        for format in [
            TextureFormat::R32Float,
            TextureFormat::Rg32Float,
            TextureFormat::Rgba32Float,
        ] {
            let capability = formats.iter().find(|value| value.format == format).unwrap();
            assert!(!capability
                .features
                .contains(TextureFormatFeatures::FILTERABLE));
            assert!(capability
                .features
                .contains(TextureFormatFeatures::BLENDABLE));
        }
        let rgba16 = formats
            .iter()
            .find(|value| value.format == TextureFormat::Rgba16Float)
            .unwrap();
        assert!(rgba16.features.contains(TextureFormatFeatures::FILTERABLE));

        let formats =
            format_capabilities(false, false, true, MTLReadWriteTextureTier::TierNone, &[1]);
        for format in [
            TextureFormat::R32Float,
            TextureFormat::Rg32Float,
            TextureFormat::Rgba32Float,
        ] {
            let capability = formats.iter().find(|value| value.format == format).unwrap();
            assert!(capability
                .features
                .contains(TextureFormatFeatures::FILTERABLE));
        }
    }
}
