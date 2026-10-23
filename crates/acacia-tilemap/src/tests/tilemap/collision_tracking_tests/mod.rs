use acacia_core::AssetId;
use acacia_loader::Handle;

use super::*;

fn rect(x: i32, y: i32, w: i32, h: i32) -> RectInt {
    RectInt::new(IVec2::new(x, y), IVec2::new(w, h))
}

fn tilemap(bounds: RectInt) -> Tilemap2D {
    Tilemap2D::empty(
        Handle::<Tileset>::new(AssetId::new()),
        Handle::<TileData>::new(AssetId::new()),
        bounds,
        0,
        0,
    )
}

#[test]
fn new_tilemap_starts_fully_invalidated() {
    let map = tilemap(rect(0, 0, 64, 64));
    assert_eq!(
        map.collision_invalidation_since(0),
        TilemapCollisionInvalidation::All
    );
}

#[test]
fn tile_mutations_mark_only_their_fixed_chunks() {
    let mut map = tilemap(rect(0, 0, 192, 128));
    let observed = map.revision();

    map.set_tile(IVec2::new(63, 63), TileCell::new(1)).unwrap();
    map.set_tile(IVec2::new(64, 63), TileCell::new(1)).unwrap();
    map.set_tile(IVec2::new(191, 127), TileCell::new(1))
        .unwrap();

    assert_eq!(
        map.collision_invalidation_since(observed),
        TilemapCollisionInvalidation::Chunks(vec![
            TilemapCollisionChunk { x: 0, y: 0 },
            TilemapCollisionChunk { x: 1, y: 0 },
            TilemapCollisionChunk { x: 2, y: 1 },
        ])
    );
}

#[test]
fn unchanged_tile_write_marks_nothing() {
    let mut map = tilemap(rect(0, 0, 32, 32));
    let observed = map.revision();

    map.set_tile(IVec2::new(0, 0), TileCell::EMPTY).unwrap();

    assert_eq!(
        map.collision_invalidation_since(observed),
        TilemapCollisionInvalidation::None
    );
}

#[test]
fn projection_and_bulk_data_changes_invalidate_all() {
    let mut map = tilemap(rect(0, 0, 2, 2));
    let before_projection = map.revision();
    map = map.with_projection(Projection::Isometric);
    assert_eq!(
        map.collision_invalidation_since(before_projection),
        TilemapCollisionInvalidation::All
    );

    let before_data = map.revision();
    map.apply_tile_data(
        &TileData::new(
            rect(0, 0, 2, 2),
            vec![
                TileCell::new(0),
                TileCell::EMPTY,
                TileCell::new(0),
                TileCell::EMPTY,
            ],
        )
        .unwrap(),
    );
    assert_eq!(
        map.collision_invalidation_since(before_data),
        TilemapCollisionInvalidation::All
    );
}

#[test]
fn dependency_and_grid_mutators_invalidate_all() {
    let mut map = tilemap(rect(0, 0, 2, 2));

    let before_tileset = map.revision();
    map.set_tileset(Handle::<Tileset>::new(AssetId::new()));
    assert_eq!(
        map.collision_invalidation_since(before_tileset),
        TilemapCollisionInvalidation::All
    );

    let before_tile_data = map.revision();
    map.set_tile_data(Handle::<TileData>::new(AssetId::new()));
    assert_eq!(
        map.collision_invalidation_since(before_tile_data),
        TilemapCollisionInvalidation::All
    );

    let before_grid = map.revision();
    map.resize_bounds(rect(0, 0, 3, 1)).unwrap();
    assert_eq!(map.cell_bounds(), rect(0, 0, 3, 1));
    assert_eq!(
        map.collision_invalidation_since(before_grid),
        TilemapCollisionInvalidation::All
    );
}

#[test]
fn chunks_count_from_the_bounds_min() {
    let mut map = tilemap(rect(-64, -64, 128, 128));
    let observed = map.revision();

    map.set_tile(IVec2::new(-64, -64), TileCell::new(1))
        .unwrap();
    map.set_tile(IVec2::new(0, 0), TileCell::new(1)).unwrap();

    assert_eq!(
        map.collision_invalidation_since(observed),
        TilemapCollisionInvalidation::Chunks(vec![
            TilemapCollisionChunk { x: 0, y: 0 },
            TilemapCollisionChunk { x: 1, y: 1 },
        ])
    );
}

#[test]
fn growing_the_bounds_invalidates_all() {
    let mut map = tilemap(rect(0, 0, 2, 2));
    let observed = map.revision();

    map.set_tile(IVec2::new(-1, 0), TileCell::new(1)).unwrap();

    assert_eq!(map.cell_bounds(), rect(-1, 0, 3, 2));
    assert_eq!(
        map.collision_invalidation_since(observed),
        TilemapCollisionInvalidation::All
    );
}
