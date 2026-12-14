use std::collections::BTreeSet;

use acacia_rhi::TextureFormat;

use super::{SpriteAlphaEncoding, SpriteTargetSpace, sprite_bindless_defines, sprite_defines};

#[test]
fn shader_defines_encode_only_display_colors_on_non_srgb_targets() {
    for (space, format, encode) in [
        (SpriteTargetSpace::Display, TextureFormat::Rgba8Unorm, true),
        (SpriteTargetSpace::Display, TextureFormat::Rgba8UnormSrgb, false),
        (SpriteTargetSpace::SceneReferred, TextureFormat::Rgba16Float, false),
        (SpriteTargetSpace::Linear, TextureFormat::Rgba8Unorm, false),
    ] {
        for alpha in [SpriteAlphaEncoding::Straight, SpriteAlphaEncoding::Premultiplied] {
            let mut expected = BTreeSet::new();
            if encode {
                expected.insert("TARGET_NEEDS_SRGB_ENCODE".to_owned());
            }
            if alpha == SpriteAlphaEncoding::Premultiplied {
                expected.insert("PREMULTIPLIED_ALPHA".to_owned());
            }
            assert_eq!(sprite_defines(format, alpha, space), expected, "{space:?}, {alpha:?}");
        }
    }
}

#[test]
fn bindless_shader_defines_encode_only_display_colors_on_non_srgb_targets() {
    for (space, format, encode) in [
        (SpriteTargetSpace::Display, TextureFormat::Rgba8Unorm, true),
        (SpriteTargetSpace::Display, TextureFormat::Rgba8UnormSrgb, false),
        (SpriteTargetSpace::SceneReferred, TextureFormat::Rgba16Float, false),
        (SpriteTargetSpace::Linear, TextureFormat::Rgba8Unorm, false),
    ] {
        let mut expected = BTreeSet::from(["BINDLESS".to_owned()]);
        if encode {
            expected.insert("TARGET_NEEDS_SRGB_ENCODE".to_owned());
        }
        assert_eq!(sprite_bindless_defines(format, space), expected, "{space:?}");
    }
}
