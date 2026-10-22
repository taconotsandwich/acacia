use acacia_core::{AssetId, Entity};
use acacia_ecs::{GlobalTransform2D, RenderLayers};
use acacia_loader::Handle;
use acacia_render2d::{Camera2D, PixelsPerUnit, Rect2, RenderCamera2D, ScreenSize, TextureAtlas};
use glam::{IVec2, UVec2, Vec2};

use super::*;
use crate::frame_prep::prepare_tilemap_frame_system;
use crate::tile_data::TileCell;
use crate::tilemap::Tilemap2D;
use crate::tileset::{TileDef, Tileset};

#[test]
fn contributor_has_tilemap_identity() {
    assert_eq!(TILEMAP_DRAW_CONTRIBUTOR.id(), "acacia::tilemap");
}

fn transform(x: f32) -> GlobalTransform2D {
    GlobalTransform2D {
        position: Vec2::new(x, 0.0),
        ..GlobalTransform2D::default()
    }
}

fn world_with_tilemap() -> (World, Entity) {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.register_component::<GlobalTransform2D>("GlobalTransform2D");
    world.insert_resource(ScreenSize {
        width: 200,
        height: 100,
    });
    world.insert_resource(PixelsPerUnit(16.0));
    let atlas = Handle::<TextureAtlas>::new(AssetId::new());
    atlas.set_loading();
    atlas.set_loaded(TextureAtlas {
        width: 16,
        height: 16,
        ..Default::default()
    });
    let tileset = Handle::<Tileset>::new(AssetId::new());
    tileset.set_loading();
    tileset.set_loaded(Tileset {
        atlas,
        tile_size: UVec2::splat(16),
        tiles: vec![TileDef::from_rect(Rect2::new(
            Vec2::ZERO,
            Vec2::splat(16.0),
        ))],
    });
    let tilemap = Tilemap2D::with_tiles(
        tileset,
        Handle::new(AssetId::new()),
        crate::RectInt::new(IVec2::ZERO, IVec2::ONE),
        0,
        0,
        vec![TileCell::new(0)],
    )
    .unwrap();
    let entity = world.spawn();
    world.add_component(entity, tilemap);
    world.add_component(entity, transform(0.0));
    (world, entity)
}

#[test]
fn a_camera_job_prepares_the_tilemaps_that_camera_sees() {
    let (mut world, _) = world_with_tilemap();
    let active = world.spawn();
    world.add_component(
        active,
        Camera2D {
            priority: 1,
            ..Camera2D::default()
        },
    );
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
            camera: Camera2D {
                culling_mask: mask,
                ..Camera2D::default()
            },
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
