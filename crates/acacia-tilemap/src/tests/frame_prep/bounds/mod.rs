//! The render path draws the dense cells from the min cell of the bounds,
//! wherever the bounds lie.

use super::*;

// 16 px tiles at 16 pixels per unit: one world unit per cell.
const PPU: f32 = 16.0;

fn everywhere() -> Rect2 {
    Rect2::new(Vec2::splat(-100.0), Vec2::splat(100.0))
}

#[test]
fn shifted_bounds_draw_from_their_min_cell() {
    let tilemap = make_tilemap_in(bounds(-2, 3, 3, 2), (0..6).map(cell).collect(), 0, 0);
    let tileset = make_tileset(UVec2::new(16, 16));
    let atlas = make_atlas(256, 256);

    let result = prepare_tilemap(
        &tilemap,
        &tileset,
        &atlas,
        0,
        Vec2::new(10.0, 0.0),
        PPU,
        everywhere(),
    )
    .unwrap();

    assert_eq!(result.info.origin, [8.0, 3.0]);
    assert_eq!(result.info.range_origin, [0, 0]);
    assert_eq!(result.info.range_size, [3, 2]);
    assert_eq!(
        result.tile_buffer.as_ref(),
        &[gpu(0), gpu(1), gpu(2), gpu(3), gpu(4), gpu(5)]
    );
}

#[test]
fn the_cull_follows_shifted_bounds() {
    // The bounds cover world x in [-8, -4) and y in [0, 4).
    let tilemap = make_tilemap_in(bounds(-8, 0, 4, 4), vec![cell(0); 16], 0, 0);
    let tileset = make_tileset(UVec2::new(16, 16));
    let atlas = make_atlas(256, 256);

    let over_cell_zero = Rect2::new(Vec2::ZERO, Vec2::splat(4.0));
    assert!(
        prepare_tilemap(
            &tilemap,
            &tileset,
            &atlas,
            0,
            Vec2::ZERO,
            PPU,
            over_cell_zero
        )
        .is_none()
    );

    let over_cell = Rect2::new(Vec2::new(-5.9, 1.1), Vec2::new(-5.1, 1.9));
    let result =
        prepare_tilemap(&tilemap, &tileset, &atlas, 0, Vec2::ZERO, PPU, over_cell).unwrap();
    // Cell (-6, 1) is local index (2, 1) from the min cell (-8, 0).
    assert_eq!(result.info.range_origin, [2, 1]);
    assert_eq!(result.info.range_size, [1, 1]);
    assert_eq!(result.visible_cell_count(), 1);
}

#[test]
fn isometric_bounds_shift_the_origin_along_the_diamond() {
    let tilemap = make_tilemap_in(bounds(1, 0, 2, 2), (0..4).map(cell).collect(), 0, 0)
        .with_projection(crate::tilemap::Projection::Isometric);
    let tileset = make_tileset(UVec2::new(16, 16));
    let atlas = make_atlas(256, 256);

    let result =
        prepare_tilemap(&tilemap, &tileset, &atlas, 0, Vec2::ZERO, PPU, everywhere()).unwrap();

    // Cell (1, 0) sits half a tile right and half a tile down of cell (0, 0).
    assert_eq!(result.info.origin, [0.5, -0.5]);
    assert_eq!(result.info.range_size, [2, 2]);
    assert_eq!(
        result.cell_coords.as_ref(),
        &[[0, 0], [1, 0], [0, 1], [1, 1]]
    );
}
