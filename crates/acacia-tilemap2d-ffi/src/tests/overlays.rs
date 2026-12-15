use crate::overlays::*;
use acacia_core::Entity;
use acacia_scripting_core::script_commands::{begin_script_overlay, end_script_overlay};

#[test]
fn tile_writes_merge_by_cell_preserve_clears_and_reset_with_scope() {
    let entity = Entity::new(45, 1);
    let other = Entity::new(46, 1);
    begin_script_overlay();
    overlay_record_tilemap_tile(entity, 1, 2, Some(7));
    overlay_record_tilemap_tile(entity, 3, 4, Some(8));
    overlay_record_tilemap_tile(entity, 1, 2, None);
    assert_eq!(overlay_get_tilemap_tile(entity, 1, 2), Some(None));
    assert_eq!(overlay_get_tilemap_tile(entity, 3, 4), Some(Some(8)));
    assert_eq!(overlay_get_tilemap_tile(entity, 5, 6), None);
    assert_eq!(overlay_get_tilemap_tile(other, 1, 2), None);
    begin_script_overlay();
    assert_eq!(overlay_get_tilemap_tile(entity, 1, 2), None);
    assert_eq!(overlay_get_tilemap_tile(entity, 3, 4), None);
    overlay_record_tilemap_tile(entity, 1, 2, Some(9));
    end_script_overlay();
    assert_eq!(overlay_get_tilemap_tile(entity, 1, 2), None);
}
