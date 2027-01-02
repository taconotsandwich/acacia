use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_app::RenderLayerMask;
use acacia_core::{AssetId, Entity, Rect, Vector2, Vector2Int};
use acacia_ecs::{RenderLayers, WorldTransform2D};
use acacia_loader::Handle;
use acacia_render2d::{Camera2D, PixelsPerUnit, RenderCamera2D, ScreenSize, TextureAtlas};
use glam::{UVec2, Vec2};

use super::*;
use crate::frame_prep::prepare_tilemap_frame_system;
use crate::tile_data::{TileCell2D, TileData2D};
use crate::tilemap::Tilemap2D;
use crate::tileset::{TileDef2D, Tileset2D};

#[test]
fn contributor_has_tilemap_identity() {
    assert_eq!(TILEMAP_DRAW_CONTRIBUTOR.id(), "acacia::tilemap");
}

fn transform(x: f32) -> WorldTransform2D {
    acacia_ecs::engine::world_transform_2d(Vec2::new(x, 0.0), 0.0, glam::Vec2::ONE)
}

fn world_with_tilemap() -> (World, Entity) {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.insert_resource(ScreenSize::new(200, 100));
    world.insert_resource(PixelsPerUnit::new(16.0));
    let atlas = Handle::<TextureAtlas>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&atlas);
    acacia_loader::engine::handle_set_loaded(
        &atlas,
        acacia_render2d::engine::texture_atlas_from_data(acacia_render2d::engine::TextureAtlasData {
            width: 16,
            height: 16,
            ..Default::default()
        }),
    );
    let tileset = Handle::<Tileset2D>::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tileset);
    acacia_loader::engine::handle_set_loaded(
        &tileset,
        crate::engine::tilemap2d::new_tileset_2d(
            atlas,
            UVec2::splat(16),
            vec![TileDef2D::from_rect(Rect::from_min_max(
                Vector2::ZERO,
                Vector2::splat(16.0),
            ))],
        ),
    );
    let tilemap = Tilemap2D::default()
        .with_tileset_handle(tileset)
        .with_tile_data_handle(Handle::new(AssetId::new()))
        .with_cells(
            TileData2D::new(
                acacia_core::RectInt::new(Vector2Int::ZERO, Vector2Int::ONE),
                vec![TileCell2D::new(0)],
            )
            .unwrap(),
        );
    let entity = world.spawn();
    world.add_component(entity, tilemap);
    world.add_component(entity, transform(0.0));
    (world, entity)
}

#[test]
fn a_camera_job_prepares_the_tilemaps_that_camera_sees() {
    let (mut world, _) = world_with_tilemap();
    let active = world.spawn();
    world.add_component(active, Camera2D::default().with_priority(1));
    world.add_component(active, transform(1_000.0));
    let job = RenderCamera2D {
        entity: world.spawn(),
        camera: Camera2D::default(),
        transform: transform(0.0),
    };

    prepare_tilemap_frame_system(&mut world);
    assert!(world.resource::<TilemapPreparedFrame>().tilemaps.is_empty());

    prepare_tilemap_camera_job(&mut world, &job);
    assert_eq!(world.resource::<TilemapPreparedFrame>().tilemaps.len(), 1);
}

#[test]
fn a_camera_job_prepares_only_the_tilemaps_on_its_culling_mask() {
    let (mut world, tilemap) = world_with_tilemap();
    world.register_component::<RenderLayers>("RenderLayers");
    world.add_component(tilemap, RenderLayers(1 << 2));

    for (mask, expected) in [(u32::MAX, 1), (RenderLayers::DEFAULT.0, 0), (1 << 2, 1)] {
        let job = RenderCamera2D {
            entity: world.spawn(),
            camera: Camera2D::default().with_culling_mask(RenderLayerMask::new(mask)),
            transform: transform(0.0),
        };
        prepare_tilemap_camera_job(&mut world, &job);
        assert_eq!(
            world.resource::<TilemapPreparedFrame>().tilemaps.len(),
            expected,
            "mask {mask:#x}"
        );
    }
}
