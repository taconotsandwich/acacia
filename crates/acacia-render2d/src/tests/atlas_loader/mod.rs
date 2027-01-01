use super::*;
use acacia_core::{AssetId, Rect, Vector2};

#[cfg(feature = "render")]
mod textures;

#[test]
fn loader_preserves_atlas_metadata_and_texture_dependency() {
    let texture_id = AssetId::new();
    let sprite_id = AssetId::new();
    let stored = StoredTextureAtlas {
        texture: texture_id,
        width: 256,
        height: 128,
        key: "world".to_string(),
        sprites: vec![crate::sprite_asset::StoredAtlasEntry {
            name: "ground".to_string(),
            sprite_id,
            rect: Rect::from_min_max(Vector2::ZERO, Vector2::new(32.0, 32.0)),
            pivot: [0.5, 0.5],
        }],
        filter_mode: acacia_core::FilterMode::default(),
        alpha_mode: crate::sprite_asset::SpriteAlphaEncoding::default(),
    };
    let bytes = acacia_binary::binary_value::encode(&acacia_binary::to_value(stored).unwrap()).unwrap();
    let mut ctx = LoadContext::new(AssetId::new());

    let atlas = TextureAtlasLoader.load(&bytes, &mut ctx).unwrap();

    assert_eq!(ctx.dependencies, vec![texture_id]);
    #[cfg(feature = "render")]
    assert_eq!(atlas.texture.as_ref().map(Handle::id), Some(texture_id));
    assert_eq!(atlas.source_texture, texture_id);
    assert_eq!(atlas.key, "world");
    assert_eq!(atlas.width, 256);
    assert_eq!(atlas.height, 128);
    assert_eq!(atlas.sprites[0].sprite_id, sprite_id);
}
