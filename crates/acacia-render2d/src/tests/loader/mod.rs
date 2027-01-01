use super::*;
use acacia_core::{Rect, Vector2};
use acacia_loader::server::AssetServer;

fn load_stored<T: serde::Serialize>(stored: &T) -> Vec<u8> {
    let value = acacia_binary::to_value(stored).expect("serialize stored");
    acacia_binary::binary_value::encode(&value).unwrap()
}

#[test]
fn sprite_loader_resolves_handle_and_records_dependency() {
    let atlas_id = AssetId::new();
    let stored = crate::sprite_asset::StoredSprite {
        atlas: atlas_id,
        rect: Rect::from_min_max(Vector2::ZERO, Vector2::new(16.0, 16.0)),
        trim_rect: None,
        pivot: [0.5, 0.5],
        pixels_per_unit: 100.0,
        border: None,
        mesh: None,
        physics_shape: None,
        normal_map: None,
        color_space: acacia_core::TextureColorSpace::Srgb,
        premultiplied: true,
        filter: acacia_core::FilterMode::Nearest,
        wrap: acacia_core::TextureWrapMode::Clamp,
    };
    let bytes = load_stored(&stored);

    let mut ctx = LoadContext::new(AssetId::new());
    let sprite = SpriteLoader.load(&bytes, &mut ctx).expect("load sprite");
    assert_eq!(sprite.atlas.id(), atlas_id);
    assert_eq!(ctx.dependencies, vec![atlas_id]);
    assert_eq!(sprite.pivot, Vector2::new(0.5, 0.5));
    assert_eq!(sprite.pixels_per_unit, 100.0);
    #[cfg(feature = "render")]
    assert!(sprite.normal_map.is_none());
}

#[test]
fn sprite_loader_resolves_normal_map_dependency() {
    let atlas_id = AssetId::new();
    let normal_id = AssetId::new();
    let stored = crate::sprite_asset::StoredSprite {
        atlas: atlas_id,
        rect: Rect::from_min_max(Vector2::ZERO, Vector2::new(16.0, 16.0)),
        trim_rect: None,
        pivot: [0.5, 0.5],
        pixels_per_unit: 100.0,
        border: None,
        mesh: None,
        physics_shape: None,
        normal_map: Some(normal_id),
        color_space: acacia_core::TextureColorSpace::Srgb,
        premultiplied: true,
        filter: acacia_core::FilterMode::Nearest,
        wrap: acacia_core::TextureWrapMode::Clamp,
    };
    let bytes = load_stored(&stored);

    let mut ctx = LoadContext::new(AssetId::new());
    let sprite = SpriteLoader.load(&bytes, &mut ctx).expect("load sprite");
    assert_eq!(sprite.atlas.id(), atlas_id);
    #[cfg(feature = "render")]
    assert_eq!(sprite.normal_map.as_ref().map(Handle::id), Some(normal_id));
    assert!(ctx.dependencies.contains(&atlas_id));
    assert!(ctx.dependencies.contains(&normal_id));
}

#[test]
fn asset_server_accepts_sprite_loader_registration() {
    // Smoke test: registering the sprite and atlas loaders against an
    // AssetServer must not panic. Full Loaded-state transitions for
    // assets with dependencies are exercised in the importer pipeline
    // tests where the dependency graph is fully wired.
    let mut server = AssetServer::new();
    server.register_loader(SpriteLoader);
    crate::register_texture_atlas_data_loaders(&mut server);
    let _ = server;
}
