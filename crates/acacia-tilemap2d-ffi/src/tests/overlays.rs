use crate::overlays::*;
use acacia_core::Entity;
use acacia_scripting_core::script_commands::{begin_script_overlay, end_script_overlay};
use acacia_tilemap::TileCell2D;

#[test]
fn tile_writes_merge_by_cell_preserve_clears_and_reset_with_scope() {
    let entity = Entity::new(45, 1);
    let other = Entity::new(46, 1);
    let flipped = TileCell2D::transformed(8, true, false, true);
    begin_script_overlay();
    overlay_record_tilemap_tile(entity, 1, 2, TileCell2D::new(7));
    overlay_record_tilemap_tile(entity, 3, 4, flipped);
    overlay_record_tilemap_tile(entity, 1, 2, TileCell2D::EMPTY);
    assert_eq!(overlay_get_tilemap_tile(entity, 1, 2), Some(TileCell2D::EMPTY));
    assert_eq!(overlay_get_tilemap_tile(entity, 3, 4), Some(flipped));
    assert_eq!(overlay_get_tilemap_tile(entity, 5, 6), None);
    assert_eq!(overlay_get_tilemap_tile(other, 1, 2), None);
    begin_script_overlay();
    assert_eq!(overlay_get_tilemap_tile(entity, 1, 2), None);
    assert_eq!(overlay_get_tilemap_tile(entity, 3, 4), None);
    overlay_record_tilemap_tile(entity, 1, 2, TileCell2D::new(9));
    end_script_overlay();
    assert_eq!(overlay_get_tilemap_tile(entity, 1, 2), None);
}
