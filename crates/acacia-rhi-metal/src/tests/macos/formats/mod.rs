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
    assert!(
        rgba.features
            .contains(TextureFormatFeatures::MULTISAMPLE_X4)
    );
}

#[test]
fn float32_filtering_probe_controls_only_float32_formats() {
    let formats = format_capabilities(false, false, false, MTLReadWriteTextureTier::TierNone, &[1]);
    for format in [
        TextureFormat::R32Float,
        TextureFormat::Rg32Float,
        TextureFormat::Rgba32Float,
    ] {
        let capability = formats.iter().find(|value| value.format == format).unwrap();
        assert!(
            !capability
                .features
                .contains(TextureFormatFeatures::FILTERABLE)
        );
        assert!(
            capability
                .features
                .contains(TextureFormatFeatures::BLENDABLE)
        );
    }
    let rgba16 = formats
        .iter()
        .find(|value| value.format == TextureFormat::Rgba16Float)
        .unwrap();
    assert!(rgba16.features.contains(TextureFormatFeatures::FILTERABLE));

    let formats = format_capabilities(false, false, true, MTLReadWriteTextureTier::TierNone, &[1]);
    for format in [
        TextureFormat::R32Float,
        TextureFormat::Rg32Float,
        TextureFormat::Rgba32Float,
    ] {
        let capability = formats.iter().find(|value| value.format == format).unwrap();
        assert!(
            capability
                .features
                .contains(TextureFormatFeatures::FILTERABLE)
        );
    }
}
