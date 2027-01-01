use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::ToScript;
use acacia_core::{AssetId, Rect, RectInt, Vector2, Vector2Int};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_loader::Handle;
use acacia_render2d::Camera2D;
use acacia_tilemap::{TileCell2D, prepare_tilemap};
use glam::{IVec2, UVec2, Vec2};

/// A 4x4 tilemap of 16-pixel tiles occupying `cells`.
fn tilemap(cells: &[IVec2]) -> Tilemap2D {
    let mut tiles = vec![TileCell2D::EMPTY; 16];
    for cell in cells {
        tiles[(cell.y * 4 + cell.x) as usize] = TileCell2D::new(0);
    }
    Tilemap2D::with_tiles(
        Handle::new(AssetId::new()),
        Handle::new(AssetId::new()),
        RectInt::new(Vector2Int::ZERO, IVec2::splat(4).to_script()),
        SortLayer::new(0),
        SortOrder::new(0),
        tiles,
    )
    .unwrap()
}

#[test]
fn collect_counts_the_occupied_cells_of_each_prepared_range() {
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<Tilemap2D>("Tilemap2D");
    world.insert_resource(TileOutputCounters::default());
    let camera = world.spawn();
    world.add_component(camera, Camera2D::default());
    world.add_component(camera, WorldTransform2D::default());

    // Two of the four occupied cells lie in the 2x2 range the viewport sees.
    let map = tilemap(&[IVec2::new(0, 0), IVec2::new(1, 1), IVec2::new(2, 0), IVec2::new(3, 3)]);
    let tileset =
        acacia_tilemap::engine::tilemap2d::new_tileset_2d(Handle::new(AssetId::new()), UVec2::splat(16), Vec::new());
    let atlas = acacia_render2d::engine::texture_atlas_from_data(acacia_render2d::engine::TextureAtlasData {
        width: 64,
        height: 64,
        ..Default::default()
    });
    let viewport = Rect::from_min_max(Vector2::splat(0.05), Vector2::splat(1.95));
    let entity = world.spawn();
    let prepared = prepare_tilemap(entity, &map, &tileset, &atlas, 0, Vec2::ZERO, 16.0, viewport).unwrap();
    world.add_component(entity, map);
    // A prepared tilemap whose entity no longer holds a Tilemap2D counts its
    // visible cells but no occupied ones.
    let mut removed = prepared.clone();
    removed.entity = world.spawn();
    world.insert_resource(TilemapPreparedFrame {
        tilemaps: vec![prepared, removed],
    });

    collect(&mut world);

    let counters = world.resource::<TileOutputCounters>();
    assert_eq!(counters.tilemaps, 2);
    assert_eq!(counters.cells, 2 * 4);
    assert_eq!(counters.nonzero, 2);
    assert_eq!(counters.atlases, 0, "neither atlas texture is uploaded");
    assert_eq!(counters.viewable_atlases, 0);
}
