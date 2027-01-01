//! What a UI image names, and which images show nothing.

use acacia_core::engine::{TextureRefParts, texture_ref_from_parts};
use acacia_core::{AssetId, AssetRef, TextureRef};
use acacia_image::Texture;
use acacia_render::render_texture_asset::RenderTexture;

use crate::element_image::{UIImage, UIImageParts, ui_image_from_parts, ui_image_parts};

#[test]
fn the_nil_image_is_the_default_and_a_nil_texture() {
    assert!(UIImage::nil().is_nil());
    assert_eq!(UIImage::default(), UIImage::nil());
    assert_eq!(UIImage::nil(), UIImage::Texture(TextureRef::nil()));
    assert!(UIImage::from(AssetRef::<Texture>::nil()).is_nil());
    assert!(UIImage::from(AssetRef::<RenderTexture>::nil()).is_nil());
}

#[test]
fn a_texture_asset_and_a_render_texture_asset_name_their_kinds() {
    let id = AssetId::new();
    let texture = UIImage::from(AssetRef::<Texture>::new(id));
    let target = UIImage::from(AssetRef::<RenderTexture>::new(id));
    assert_eq!(
        texture,
        UIImage::Texture(texture_ref_from_parts(TextureRefParts::Texture(id)))
    );
    assert_eq!(
        target,
        UIImage::Texture(texture_ref_from_parts(TextureRefParts::RenderTexture(id)))
    );
    assert_ne!(texture, target);
    assert!(!texture.is_nil());
    let runtime = UIImage::from(texture_ref_from_parts(TextureRefParts::RuntimeTexture(7)));
    assert_eq!(
        runtime,
        UIImage::Texture(texture_ref_from_parts(TextureRefParts::RuntimeTexture(7)))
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

#[test]
fn every_texture_image_comes_back_from_its_parts() {
    let id = AssetId::new();
    for parts in [
        TextureRefParts::Nil,
        TextureRefParts::Texture(id),
        TextureRefParts::RenderTexture(id),
        TextureRefParts::RuntimeTexture(3),
        TextureRefParts::RuntimeRenderTexture(4),
    ] {
        let texture = texture_ref_from_parts(parts);
        let image = UIImage::from(texture);
        assert_eq!(ui_image_parts(image), UIImageParts::Texture(texture));
        assert_eq!(ui_image_from_parts(UIImageParts::Texture(texture)), Some(image));
    }
}

#[cfg(feature = "rendering2d")]
#[test]
fn a_sprite_comes_back_from_its_parts() {
    let id = AssetId::new();
    let sprite = UIImage::from(AssetRef::<acacia_render2d::Sprite>::new(id));
    assert_eq!(ui_image_parts(sprite), UIImageParts::Sprite(id));
    assert_eq!(ui_image_from_parts(UIImageParts::Sprite(id)), Some(sprite));
    assert_eq!(
        ui_image_from_parts(UIImageParts::Sprite(AssetId::NIL)),
        Some(UIImage::nil())
    );
}

#[cfg(not(feature = "rendering2d"))]
#[test]
fn a_sprite_spells_no_image_without_the_2d_rendering_package() {
    assert_eq!(ui_image_from_parts(UIImageParts::Sprite(AssetId::new())), None);
}
