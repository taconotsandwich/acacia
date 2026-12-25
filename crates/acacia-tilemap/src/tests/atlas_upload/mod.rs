use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, RectInt};
use acacia_ecs::World;
use acacia_gpu::TextureStore;
use acacia_image::{ImageFormat, Texture};
use acacia_loader::Handle;
use acacia_render2d::{SpriteAtlasTextures, TextureAtlas};
use glam::{IVec2, UVec2};

use crate::tile_data::TileCell2D;
use crate::tilemap::Tilemap2D;
use crate::tileset::Tileset2D;

use super::upload_tilemap_atlas_textures_system;

#[test]
fn uploads_tilemap_tileset_atlas_texture_into_sprite_cache() {
    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };

    let tex_handle = Handle::<Texture>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tex_handle);
    acacia_loader::engine::handle_set_loaded(
        &tex_handle,
        acacia_image::engine::texture_new(2, 2, ImageFormat::Rgba8, vec![255; 16], Vec::new()),
    );

    let atlas_id = AssetId::new();
    let atlas_handle = Handle::<TextureAtlas>::new(atlas_id);
    acacia_loader::engine::handle_set_loading(&atlas_handle);
    acacia_loader::engine::handle_set_loaded(
        &atlas_handle,
        acacia_render2d::engine::texture_atlas_from_data(acacia_render2d::engine::TextureAtlasData {
            texture: Some(tex_handle),
            gpu_texture: None,
            width: 2,
            height: 2,
            ..Default::default()
        }),
    );

    let tileset_handle = Handle::<Tileset2D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tileset_handle);
    acacia_loader::engine::handle_set_loaded(
        &tileset_handle,
        Tileset2D {
            atlas: atlas_handle,
            tile_size: UVec2::splat(2),
            tiles: Vec::new(),
        },
    );

    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.insert_resource(gpu);
    world.insert_resource(TextureStore::new());
    world.insert_resource(SpriteAtlasTextures::new());

    let entity = world.spawn();
    let tilemap = Tilemap2D::with_tiles(
        tileset_handle,
        Handle::new(AssetId::new()),
        RectInt::new(IVec2::ZERO, IVec2::ONE),
        SortLayer::new(0),
        SortOrder::new(0),
        vec![TileCell2D::new(0)],
    )
    .unwrap();
    world.add_component(entity, tilemap);

    upload_tilemap_atlas_textures_system(&mut world);

    assert!(world.resource::<SpriteAtlasTextures>().contains(atlas_id));
}
