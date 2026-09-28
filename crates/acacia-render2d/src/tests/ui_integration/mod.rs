use super::*;

#[test]
fn camera2d_provider_sanitizes_viewport() {
    let mut world = acacia_ecs::World::new();
    world.register_enableable_component::<Camera2D>("Camera2D");
    let camera = world.spawn();
    world.add_component(
        camera,
        Camera2D {
            viewport: [0.25, 0.0, 2.0, 1.0],
            ..Camera2D::default()
        },
    );

    let mut viewports = HashMap::new();
    camera2d_ui_viewports_into(&world, &mut viewports);

    assert_eq!(
        viewports.get(&camera),
        Some(&acacia_render::CameraViewport {
            x: 0.25,
            y: 0.0,
            width: 0.75,
            height: 1.0,
        })
    );
}

#[test]
fn camera2d_target_validator_matches_camera_component() {
    let mut world = acacia_ecs::World::new();
    world.register_enableable_component::<Camera2D>("Camera2D");
    let camera = world.spawn();
    let plain = world.spawn();
    world.add_component(camera, Camera2D::default());

    assert!(is_camera2d_target(&world, camera));
    assert!(!is_camera2d_target(&world, plain));
}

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
    let bytes = acacia_binary::binary_value::encode(&acacia_binary::to_value(stored).unwrap());
    let sprite = Sprite::from_atlas(
        Handle::new(atlas_id),
        crate::Rect2::new(Vec2::new(1.0, 0.0), Vec2::new(2.0, 1.0)),
        Vec2::ZERO,
        1.0,
    );
    let mut image = b"ATEX".to_vec();
    for value in [
        1u32,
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
    assert!(atlas.get().is_some(), "{:?}", atlas.error());
    assert!(sprite.atlas.get().is_none());
    assert!(atlas
        .get()
        .unwrap()
        .texture
        .as_ref()
        .unwrap()
        .get()
        .is_none());

    let (resolved_atlas, resolved_texture) = resolve_sprite_dependencies(&server, &sprite).unwrap();
    assert_eq!(resolved_texture.data, [255, 0, 0, 255, 0, 255, 0, 255]);
    assert_eq!(
        sprite_ui_image_uv(&sprite, &resolved_atlas),
        ResolvedUiImage {
            uv_min: [0.5, 0.0],
            uv_max: [1.0, 1.0],
            size_px: [1.0, 1.0],
        }
    );
}
