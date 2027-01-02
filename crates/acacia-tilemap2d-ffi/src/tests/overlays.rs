use crate::overlays::*;
use acacia_core::Entity;
use acacia_core::engine::EntityBits;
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

#[test]
fn tint_writes_keep_the_last_color_and_palette_per_entity_and_reset_with_scope() {
    use acacia_core::Color;

    let entity = Entity::new(47, 1);
    let other = Entity::new(48, 1);
    begin_script_overlay();
    assert_eq!(overlay_get_tilemap_color(entity), None);
    assert_eq!(overlay_read_tilemap_tint_palette(entity, <[Color]>::len), None);

    overlay_record_tilemap_color(entity, Color::RED);
    overlay_record_tilemap_color(entity, Color::BLUE);
    overlay_record_tilemap_tint_palette(entity, vec![Color::WHITE, Color::GREEN]);
    overlay_record_tilemap_tint_palette(entity, vec![Color::WHITE]);
    assert_eq!(overlay_get_tilemap_color(entity), Some(Color::BLUE));
    assert_eq!(
        overlay_read_tilemap_tint_palette(entity, <[Color]>::to_vec),
        Some(vec![Color::WHITE])
    );
    assert_eq!(overlay_get_tilemap_color(other), None);
    assert_eq!(overlay_read_tilemap_tint_palette(other, <[Color]>::len), None);

    end_script_overlay();
    assert_eq!(overlay_get_tilemap_color(entity), None);
    assert_eq!(overlay_read_tilemap_tint_palette(entity, <[Color]>::len), None);
}

#[test]
fn layout_writes_keep_the_last_settings_per_entity_and_reset_with_scope() {
    use acacia_tilemap::TilemapProjection;
    use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};

    let entity = Entity::new(49, 1);
    let other = Entity::new(50, 1);
    let layout = |projection, hex_side_length| TilemapLayout {
        projection,
        stagger_axis: TilemapStaggerAxis::X,
        stagger_index: TilemapStaggerIndex::Even,
        hex_side_length,
    };
    begin_script_overlay();
    assert_eq!(overlay_get_tilemap_layout(entity), None);

    overlay_record_tilemap_layout(entity, layout(TilemapProjection::Staggered, 0));
    overlay_record_tilemap_layout(entity, layout(TilemapProjection::Hexagonal, 6));
    assert_eq!(
        overlay_get_tilemap_layout(entity),
        Some(layout(TilemapProjection::Hexagonal, 6))
    );
    assert_eq!(overlay_get_tilemap_layout(other), None);

    end_script_overlay();
    assert_eq!(overlay_get_tilemap_layout(entity), None);
}

#[test]
fn auto_tile_seed_writes_keep_the_last_value_per_entity_and_reset_with_scope() {
    let entity = Entity::new(51, 1);
    let other = Entity::new(52, 1);
    begin_script_overlay();
    assert_eq!(overlay_get_tilemap_auto_tile_seed(entity), None);
    overlay_record_tilemap_auto_tile_seed(entity, 77);
    overlay_record_tilemap_auto_tile_seed(entity, 999);
    assert_eq!(overlay_get_tilemap_auto_tile_seed(entity), Some(999));
    assert_eq!(overlay_get_tilemap_auto_tile_seed(other), None);
    end_script_overlay();
    assert_eq!(overlay_get_tilemap_auto_tile_seed(entity), None);
}
