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
fn new_tilemap_starts_with_every_row_dirty() {
    let map = tilemap(rect(0, 0, 4, 4));
    assert_eq!(map.render_rows_since(0), DirtyInvalidation::All);
}

#[test]
fn tile_writes_mark_their_local_rows() {
    let mut map = tilemap(rect(-2, 10, 8, 8));
    let observed = map.content_revision();

    map.set_tile(Vector2Int::new(-2, 15), TileCell2D::new(1)).unwrap();
    map.set_tile(Vector2Int::new(5, 10), TileCell2D::new(1)).unwrap();
    map.set_tile(Vector2Int::new(0, 15), TileCell2D::new(2)).unwrap();

    assert_eq!(map.render_rows_since(observed), DirtyInvalidation::Keys(vec![0, 5]));
}

#[test]
fn unchanged_tile_write_marks_no_row() {
    let mut map = tilemap(rect(0, 0, 4, 4));
    let observed = map.content_revision();

    map.set_tile(Vector2Int::new(1, 1), TileCell2D::EMPTY).unwrap();

    assert_eq!(map.render_rows_since(observed), DirtyInvalidation::None);
}

#[test]
fn metadata_changes_leave_the_cells_clean() {
    let mut map = tilemap(rect(0, 0, 4, 4));
    let observed = map.content_revision();

    map.set_projection(TilemapProjection::Isometric);
    map.set_tileset_handle(Handle::<Tileset2D>::new(AssetId::new()));
    map.set_tile_data_handle(Handle::<TileData2D>::new(AssetId::new()));

    assert_ne!(map.content_revision(), observed);
    assert_eq!(map.render_rows_since(observed), DirtyInvalidation::None);
}

#[test]
fn bounds_and_bulk_changes_mark_every_row() {
    let mut map = tilemap(rect(0, 0, 2, 2));

    let before_grow = map.content_revision();
    map.set_tile(Vector2Int::new(-1, 0), TileCell2D::new(1)).unwrap();
    assert_eq!(map.render_rows_since(before_grow), DirtyInvalidation::All);

    let before_resize = map.content_revision();
    map.resize_bounds(rect(0, 0, 3, 1)).unwrap();
    assert_eq!(map.render_rows_since(before_resize), DirtyInvalidation::All);

    let before_compress = map.content_revision();
    map.compress_bounds().unwrap();
    assert_eq!(map.render_rows_since(before_compress), DirtyInvalidation::All);

    let before_apply = map.content_revision();
    map.replace_tile_data(&TileData2D::new(rect(0, 0, 1, 1), vec![TileCell2D::new(0)]).unwrap());
    assert_eq!(map.render_rows_since(before_apply), DirtyInvalidation::All);

    let before_frame = map.content_revision();
    map.set_tile_data_frame(Handle::<TileData2D>::new(AssetId::new()));
    assert_eq!(map.render_rows_since(before_frame), DirtyInvalidation::All);
}

#[test]
fn edits_keep_the_row_history_and_clones_start_their_own() {
    let mut map = tilemap(rect(0, 0, 2, 2));
    let history = map.render_history();

    map.set_tile(Vector2Int::new(1, 1), TileCell2D::new(1)).unwrap();
    map.set_tile(Vector2Int::new(4, 4), TileCell2D::new(2)).unwrap();
    map.set_projection(TilemapProjection::Isometric);
    assert_eq!(map.render_history(), history);

    let clone = map.clone();
    let rebuilt = tilemap(map.cell_bounds());
    assert_ne!(clone.render_history(), history);
    assert_ne!(rebuilt.render_history(), history);
    assert_ne!(rebuilt.render_history(), clone.render_history());
}
