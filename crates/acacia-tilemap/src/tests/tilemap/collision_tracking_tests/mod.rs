use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, Vector2Int};
use acacia_loader::Handle;

use super::*;

fn rect(x: i32, y: i32, w: i32, h: i32) -> RectInt {
    RectInt::new(Vector2Int::new(x, y), Vector2Int::new(w, h))
}

fn tilemap(bounds: RectInt) -> Tilemap2D {
    Tilemap2D::empty(
        Handle::<Tileset2D>::new(AssetId::new()),
        Handle::<TileData2D>::new(AssetId::new()),
        bounds,
        SortLayer::new(0),
        SortOrder::new(0),
    )
}

#[test]
fn new_tilemap_starts_fully_invalidated() {
    let map = tilemap(rect(0, 0, 64, 64));
    assert_eq!(map.collision_invalidation_since(0), DirtyInvalidation::All);
}

#[test]
fn tile_mutations_mark_only_their_fixed_chunks() {
    let mut map = tilemap(rect(0, 0, 192, 128));
    let observed = map.content_revision();

    map.set_tile(Vector2Int::new(63, 63), TileCell2D::new(1)).unwrap();
    map.set_tile(Vector2Int::new(64, 63), TileCell2D::new(1)).unwrap();
    map.set_tile(Vector2Int::new(191, 127), TileCell2D::new(1)).unwrap();

    assert_eq!(
        map.collision_invalidation_since(observed),
        DirtyInvalidation::Keys(vec![
            TilemapCollisionChunk { x: 0, y: 0 },
            TilemapCollisionChunk { x: 1, y: 0 },
            TilemapCollisionChunk { x: 2, y: 1 },
        ])
    );
}

#[test]
fn unchanged_tile_write_marks_nothing() {
    let mut map = tilemap(rect(0, 0, 32, 32));
    let observed = map.content_revision();

    map.set_tile(Vector2Int::new(0, 0), TileCell2D::EMPTY).unwrap();

    assert_eq!(map.collision_invalidation_since(observed), DirtyInvalidation::None);
}

#[test]
fn projection_and_bulk_data_changes_invalidate_all() {
    let mut map = tilemap(rect(0, 0, 2, 2));
    let before_projection = map.content_revision();
    map = map.with_projection(TilemapProjection::Isometric);
    assert_eq!(
        map.collision_invalidation_since(before_projection),
        DirtyInvalidation::All
    );

    let before_data = map.content_revision();
    map.replace_tile_data(
        &TileData2D::new(
            rect(0, 0, 2, 2),
            vec![
                TileCell2D::new(0),
                TileCell2D::EMPTY,
                TileCell2D::new(0),
                TileCell2D::EMPTY,
            ],
        )
        .unwrap(),
    );
    assert_eq!(map.collision_invalidation_since(before_data), DirtyInvalidation::All);
}

#[test]
fn dependency_and_grid_mutators_invalidate_all() {
    let mut map = tilemap(rect(0, 0, 2, 2));

    let before_tileset = map.content_revision();
    map.set_tileset_handle(Handle::<Tileset2D>::new(AssetId::new()));
    assert_eq!(map.collision_invalidation_since(before_tileset), DirtyInvalidation::All);

    let before_tile_data = map.content_revision();
    map.set_tile_data_handle(Handle::<TileData2D>::new(AssetId::new()));
    assert_eq!(
        map.collision_invalidation_since(before_tile_data),
        DirtyInvalidation::All
    );

    let before_grid = map.content_revision();
    map.resize_bounds(rect(0, 0, 3, 1)).unwrap();
    assert_eq!(map.cell_bounds(), rect(0, 0, 3, 1));
    assert_eq!(map.collision_invalidation_since(before_grid), DirtyInvalidation::All);
}

#[test]
fn chunks_count_from_the_bounds_min() {
    let mut map = tilemap(rect(-64, -64, 128, 128));
    let observed = map.content_revision();

    map.set_tile(Vector2Int::new(-64, -64), TileCell2D::new(1)).unwrap();
    map.set_tile(Vector2Int::new(0, 0), TileCell2D::new(1)).unwrap();

    assert_eq!(
        map.collision_invalidation_since(observed),
        DirtyInvalidation::Keys(vec![
            TilemapCollisionChunk { x: 0, y: 0 },
            TilemapCollisionChunk { x: 1, y: 1 },
        ])
    );
}

#[test]
fn growing_the_bounds_invalidates_all() {
    let mut map = tilemap(rect(0, 0, 2, 2));
    let observed = map.content_revision();

    map.set_tile(Vector2Int::new(-1, 0), TileCell2D::new(1)).unwrap();

    assert_eq!(map.cell_bounds(), rect(-1, 0, 3, 2));
    assert_eq!(map.collision_invalidation_since(observed), DirtyInvalidation::All);
}
