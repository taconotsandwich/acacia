//! What a UI image names, and which images show nothing.

use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_core::{AssetId, AssetRef, TextureRef};
use acacia_image::Texture;
use acacia_render::render_texture_asset::RenderTextureAsset;

use crate::element_image::UIImage;

#[test]
fn the_nil_image_is_the_default_and_a_nil_texture() {
    assert!(UIImage::nil().is_nil());
    assert_eq!(UIImage::default(), UIImage::nil());
    assert_eq!(UIImage::nil(), UIImage::Texture(TextureRef::nil()));
    assert!(UIImage::from(AssetRef::<Texture>::nil()).is_nil());
    assert!(UIImage::from(AssetRef::<RenderTextureAsset>::nil()).is_nil());
}

#[test]
fn a_texture_asset_and_a_render_texture_asset_name_their_kinds() {
    let id = AssetId::new();
    let texture = UIImage::from(AssetRef::<Texture>::new(id));
    let target = UIImage::from(AssetRef::<RenderTextureAsset>::new(id));
    assert_eq!(
        texture,
        UIImage::Texture(texture_ref_from_parts(TextureRefParts::Asset(id)))
    );
    assert_eq!(
        target,
        UIImage::Texture(texture_ref_from_parts(TextureRefParts::RenderAsset(id)))
    );
    assert_ne!(texture, target);
    assert!(!texture.is_nil());
    let runtime = UIImage::from(texture_ref_from_parts(TextureRefParts::Runtime(7)));
    assert_eq!(
        runtime,
        UIImage::Texture(texture_ref_from_parts(TextureRefParts::Runtime(7)))
    );
    assert!(!runtime.is_nil());
}

#[cfg(feature = "rendering2d")]
#[test]
fn a_sprite_names_its_asset_and_a_nil_sprite_shows_nothing() {
    use acacia_render2d::Sprite;

    let id = AssetId::new();
    let sprite = UIImage::from(AssetRef::<Sprite>::new(id));
    assert_eq!(sprite, UIImage::Sprite(AssetRef::new(id)));
    assert!(!sprite.is_nil());
    assert_ne!(sprite, UIImage::from(AssetRef::<Texture>::new(id)));
    assert_eq!(UIImage::from(AssetRef::<Sprite>::nil()), UIImage::nil());
    assert!(UIImage::Sprite(AssetRef::nil()).is_nil());
}
