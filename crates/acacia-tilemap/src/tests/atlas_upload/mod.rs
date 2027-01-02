use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_core::{AssetId, RectInt, Vector2Int};
use acacia_ecs::World;
use acacia_gpu::TextureStore;
use acacia_image::{ImageFormat, Texture};
use acacia_loader::Handle;
use acacia_render2d::{SpriteAtlasTextures, TextureAtlas};
use glam::UVec2;

use crate::tile_data::{TileCell2D, TileData2D};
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
        crate::engine::tilemap2d::new_tileset_2d(atlas_handle, UVec2::splat(2), Vec::new()),
    );

    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.insert_resource(gpu);
    world.insert_resource(TextureStore::new());
    world.insert_resource(SpriteAtlasTextures::new());

    let entity = world.spawn();
    let tilemap = Tilemap2D::default()
        .with_tileset_handle(tileset_handle)
        .with_tile_data_handle(Handle::new(AssetId::new()))
        .with_cells(
            TileData2D::new(
                RectInt::new(Vector2Int::ZERO, Vector2Int::ONE),
                vec![TileCell2D::new(0)],
            )
            .unwrap(),
        );
    world.add_component(entity, tilemap);

    upload_tilemap_atlas_textures_system(&mut world);

    assert!(world.resource::<SpriteAtlasTextures>().contains(atlas_id));
}

#[test]
fn uploads_tilemap_companion_normal_atlas_as_linear_texture() {
    use acacia_render2d::SpriteNormalMapBindings;

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };

    let atlas_tex_handle = Handle::<Texture>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&atlas_tex_handle);
    acacia_loader::engine::handle_set_loaded(
        &atlas_tex_handle,
        acacia_image::engine::texture_new(2, 2, ImageFormat::Rgba8, vec![255; 16], Vec::new()),
    );

    let atlas_id = AssetId::new();
    let atlas_handle = Handle::<TextureAtlas>::new(atlas_id);
    acacia_loader::engine::handle_set_loading(&atlas_handle);
    acacia_loader::engine::handle_set_loaded(
        &atlas_handle,
        acacia_render2d::engine::texture_atlas_from_data(acacia_render2d::engine::TextureAtlasData {
            texture: Some(atlas_tex_handle),
            gpu_texture: None,
            width: 2,
            height: 2,
            ..Default::default()
        }),
    );

    let normal_id = AssetId::new();
    let normal_handle = Handle::<Texture>::new(normal_id);
    acacia_loader::engine::handle_set_loading(&normal_handle);
    acacia_loader::engine::handle_set_loaded(
        &normal_handle,
        acacia_image::engine::texture_new(2, 2, ImageFormat::Rgba8, [128, 128, 255, 255].repeat(4), Vec::new()),
    );

    let mut tileset = crate::engine::tilemap2d::new_tileset_2d(atlas_handle, UVec2::splat(2), Vec::new());
    crate::engine::tilemap2d::tileset_2d_set_normal_atlas(&mut tileset, Some(normal_handle));
    let tileset_handle = Handle::<Tileset2D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tileset_handle);
    acacia_loader::engine::handle_set_loaded(&tileset_handle, tileset);

    let mut world = World::new();
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.insert_resource(gpu);
    world.insert_resource(TextureStore::new());
    world.insert_resource(SpriteAtlasTextures::new());

    let entity = world.spawn();
    let tilemap = Tilemap2D::default()
        .with_tileset_handle(tileset_handle)
        .with_tile_data_handle(Handle::new(AssetId::new()))
        .with_cells(
            TileData2D::new(
                RectInt::new(Vector2Int::ZERO, Vector2Int::ONE),
                vec![TileCell2D::new(0)],
            )
            .unwrap(),
        );
    world.add_component(entity, tilemap);

    upload_tilemap_atlas_textures_system(&mut world);

    let normal_gpu_id = world
        .resource::<SpriteNormalMapBindings>()
        .get(normal_id)
        .expect("companion normal atlas must be uploaded");
    let tex_store = world.resource::<TextureStore>();
    let format = tex_store.texture(normal_gpu_id).expect("normal texture").format();
    assert_eq!(
        format,
        acacia_rhi::TextureFormat::Rgba8Unorm,
        "normal map must upload as linear Rgba8Unorm, never sRGB"
    );
    let atlas_gpu_id = world
        .resource::<SpriteAtlasTextures>()
        .get(atlas_id)
        .expect("color atlas uploaded");
    assert_eq!(
        tex_store.texture(atlas_gpu_id).expect("color atlas").format(),
        acacia_rhi::TextureFormat::Rgba8UnormSrgb
    );
}
