use super::*;
use acacia_core::Vector2;

#[test]
fn imported_sprite_resolves_id_only_atlas_and_texture_dependencies() {
    use acacia_core::AssetId;
    use acacia_loader::{AssetServer, Handle};
    use glam::Vec2;

    let atlas_id = AssetId::new();
    let image_id = AssetId::new();
    let mut server = AssetServer::new();
    server.register_loader(crate::atlas_loader::TextureAtlasLoader);
    server.register_loader(acacia_image::ImageLoader);
    let mut catalog = acacia_loader::DevelopmentCatalog::new();
    catalog.register(
        image_id,
        "acacia.image.texture",
        "equipment.atex",
        Some("equipment.png"),
    );
    server.add_catalog(catalog);
    let stored = crate::sprite_asset::StoredTextureAtlas {
        texture: image_id,
        width: 2,
        height: 1,
        key: "equipment".to_string(),
        sprites: Vec::new(),
        filter_mode: Default::default(),
        alpha_mode: Default::default(),
    };
    let bytes = acacia_binary::binary_value::encode(&acacia_binary::to_value(stored).unwrap()).unwrap();
    let sprite = crate::engine::sprite_from_atlas(
        Handle::new(atlas_id),
        acacia_core::Rect::from_min_max(Vector2::new(1.0, 0.0), Vector2::new(2.0, 1.0)),
        Vec2::ZERO,
        1.0,
    );
    let mut image = b"ATEX".to_vec();
    for value in [
        acacia_image::ATEX_VERSION,
        2,
        1,
        acacia_image::ImageFormat::Rgba8.stable_id(),
        1,
        8,
    ] {
        image.extend_from_slice(&value.to_le_bytes());
    }
    image.extend_from_slice(&[255, 0, 0, 255, 0, 255, 0, 255]);
    let texture = server.load_from_bytes::<acacia_image::Texture>(image_id, &image);
    assert!(texture.get().is_some());
    let atlas = server.load_from_bytes::<TextureAtlas>(atlas_id, &bytes);
    server.process_dependencies();
    assert!(
        atlas.get().is_some(),
        "{:?}",
        acacia_loader::engine::handle_error(&atlas)
    );
    assert!(sprite.atlas.get().is_none());
    assert!(atlas.get().unwrap().texture.as_ref().unwrap().get().is_none());

    let (resolved_atlas, resolved_texture) = resolve_sprite_dependencies(&server, &sprite).unwrap();
    assert_eq!(
        acacia_image::engine::texture_data(&resolved_texture),
        [255, 0, 0, 255, 0, 255, 0, 255]
    );
    assert_eq!(
        sprite_ui_image_uv(&sprite, &resolved_atlas),
        ResolvedUIImage {
            uv_min: [0.5, 0.0],
            uv_max: [1.0, 1.0],
            size_px: [1.0, 1.0],
        }
    );
}

#[test]
fn only_an_id_the_catalog_holds_as_a_sprite_is_loaded_as_one() {
    use acacia_core::{AssetId, Rect};
    use acacia_loader::AssetServer;

    let sprite_id = AssetId::new();
    let atlas_id = AssetId::new();
    let texture_id = AssetId::new();
    let mut server = AssetServer::new();
    server.register_loader(crate::loader::SpriteLoader);
    server.register_loader(crate::atlas_loader::TextureAtlasLoader);
    server.register_loader(acacia_image::ImageLoader);
    let mut catalog = acacia_loader::DevelopmentCatalog::new();
    catalog.register(sprite_id, Sprite::TYPE_NAME, "icon.acaciadata", None);
    catalog.register(atlas_id, TextureAtlas::TYPE_NAME, "icons.acaciadata", None);
    catalog.register(texture_id, "acacia.image.texture", "icon.atex", Some("icon.png"));
    server.add_catalog(catalog);
    let encode = |value| acacia_binary::binary_value::encode(&value).unwrap();
    let mut image = b"ATEX".to_vec();
    for value in [
        acacia_image::ATEX_VERSION,
        1,
        1,
        acacia_image::ImageFormat::Rgba8.stable_id(),
        1,
        4,
    ] {
        image.extend_from_slice(&value.to_le_bytes());
    }
    image.extend_from_slice(&[255, 255, 255, 255]);
    let atlas = crate::sprite_asset::StoredTextureAtlas {
        texture: texture_id,
        width: 8,
        height: 4,
        key: "icons".to_string(),
        sprites: Vec::new(),
        filter_mode: Default::default(),
        alpha_mode: Default::default(),
    };
    let sprite = crate::sprite_asset::StoredSprite {
        atlas: atlas_id,
        rect: Rect::from_min_max(Vector2::new(2.0, 0.0), Vector2::new(6.0, 3.0)),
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
    let _texture = server.load_from_bytes::<acacia_image::Texture>(texture_id, &image);
    let _atlas = server.load_from_bytes::<TextureAtlas>(atlas_id, &encode(acacia_binary::to_value(atlas).unwrap()));
    server.process_dependencies();
    let loaded = server.load_from_bytes::<Sprite>(sprite_id, &encode(acacia_binary::to_value(sprite).unwrap()));
    server.process_dependencies();
    assert!(
        loaded.get().is_some(),
        "{:?}",
        acacia_loader::engine::handle_error(&loaded)
    );

    let sprite = catalog_sprite(&server, sprite_id).expect("the catalog holds a loaded sprite under this id");
    assert_eq!(
        sprite.rect,
        Rect::from_min_max(Vector2::new(2.0, 0.0), Vector2::new(6.0, 3.0))
    );
    assert!(catalog_sprite(&server, texture_id).is_none());
    assert!(server.get_handle::<Sprite>(texture_id).is_none());
    assert!(catalog_sprite(&server, AssetId::new()).is_none());
}

#[test]
fn sprite_assets_are_identified_while_pending_failed_or_resident() {
    use acacia_core::AssetId;
    use acacia_loader::AssetServer;

    let pending_sprite_id = AssetId::new();
    let failed_sprite_id = AssetId::new();
    let texture_id = AssetId::new();
    let atlas_id = AssetId::new();
    let mut server = AssetServer::new();
    server.register_loader(crate::loader::SpriteLoader);
    let mut catalog = acacia_loader::DevelopmentCatalog::new();
    catalog.register(pending_sprite_id, Sprite::TYPE_NAME, "pending.acaciadata", None);
    catalog.register(failed_sprite_id, Sprite::TYPE_NAME, "broken.acaciadata", None);
    catalog.register(texture_id, "acacia.image.texture", "icon.atex", Some("icon.png"));
    catalog.register(atlas_id, TextureAtlas::TYPE_NAME, "icons.acaciadata", None);
    server.add_catalog(catalog);

    assert!(is_sprite_asset(&server, pending_sprite_id));
    assert!(catalog_sprite(&server, pending_sprite_id).is_none());

    let failed = server.load_from_bytes::<Sprite>(failed_sprite_id, b"not a sprite");
    assert!(acacia_loader::engine::handle_error(&failed).is_some());
    assert!(is_sprite_asset(&server, failed_sprite_id));
    assert!(catalog_sprite(&server, failed_sprite_id).is_none());
    assert!(acacia_loader::engine::handle_error(&failed).is_some());
    assert!(server.get_handle::<acacia_image::Texture>(failed_sprite_id).is_none());

    assert!(!is_sprite_asset(&server, texture_id));
    assert!(!is_sprite_asset(&server, atlas_id));
    assert!(!is_sprite_asset(&server, AssetId::new()));
}
