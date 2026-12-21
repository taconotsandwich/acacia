use acacia_rhi::TextureFormat as RhiTextureFormat;

use super::*;
use crate::engine::{
    texture_format_from_rhi, texture_format_from_u8, texture_format_is_depth, texture_format_supports_storage,
    texture_format_to_rhi,
};

#[test]
fn depth_formats_roundtrip_and_classify() {
    for (code, format, rhi) in [
        (9, TextureFormat::Depth32Float, RhiTextureFormat::Depth32Float),
        (10, TextureFormat::Depth24Plus, RhiTextureFormat::Depth24Plus),
        (
            11,
            TextureFormat::Depth24PlusStencil8,
            RhiTextureFormat::Depth24PlusStencil8,
        ),
    ] {
        assert_eq!(format as u8, code);
        assert_eq!(texture_format_from_u8(code), Some(format));
        assert_eq!(texture_format_to_rhi(format), rhi);
        assert_eq!(texture_format_from_rhi(rhi), Some(format));
        assert!(texture_format_is_depth(format));
        assert!(!format.supports_render_texture());
        assert!(!format.supports_runtime_texture());
        assert!(!texture_format_supports_storage(format));
        assert_eq!(format.bytes_per_pixel(), 4);
    }
}

#[test]
fn color_formats_are_not_depth_and_report_storage_support() {
    for format in [
        TextureFormat::Rgba8UnormSrgb,
        TextureFormat::Rgba16Float,
        TextureFormat::R32Float,
        TextureFormat::Rgba32Float,
        TextureFormat::Rg11B10Ufloat,
        TextureFormat::Rgba8Unorm,
        TextureFormat::Rg8Unorm,
        TextureFormat::R8Unorm,
        TextureFormat::Rg16Float,
    ] {
        assert!(!texture_format_is_depth(format));
    }

    assert!(texture_format_supports_storage(TextureFormat::Rgba8Unorm));
    assert!(texture_format_supports_storage(TextureFormat::Rgba16Float));
    assert!(texture_format_supports_storage(TextureFormat::R32Float));
    assert!(texture_format_supports_storage(TextureFormat::Rgba32Float));
    assert!(!texture_format_supports_storage(TextureFormat::Rgba8UnormSrgb));
    assert!(!texture_format_supports_storage(TextureFormat::Rg11B10Ufloat));
}
