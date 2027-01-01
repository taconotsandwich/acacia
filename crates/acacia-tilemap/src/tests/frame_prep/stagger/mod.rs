//! Staggered and hexagonal layers: the uniform carries what the shader
//! needs to place every cell where `Tilemap2D::tile_to_local` puts it.

use acacia_core::Vector2;
use acacia_core::engine::ToScript;
use glam::IVec2;

use super::*;
use crate::tilemap::TilemapProjection;
use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};

// 32x16 px tiles at 16 pixels per unit: 2x1 world units per cell.
const PPU: f32 = 16.0;

fn everywhere() -> Rect {
    Rect::from_min_max(Vector2::splat(-1000.0), Vector2::splat(1000.0))
}

fn staggered_map(
    projection: TilemapProjection,
    axis: TilemapStaggerAxis,
    index: TilemapStaggerIndex,
    min: IVec2,
) -> Tilemap2D {
    make_tilemap_in(bounds(min.x, min.y, 5, 4), vec![cell(0); 20], 0, 0)
        .with_projection(projection)
        .with_stagger_axis(axis)
        .with_stagger_index(index)
        .with_hex_side_length(8)
}

/// The shader's cell placement: the unshifted start of the local cell, then
/// half a cell over on a shifted line.
fn shader_centre(info: &TilemapInfo, local: UVec2) -> Vec2 {
    let size = Vec2::from(info.tile_world_size);
    let origin = Vec2::from(info.origin);
    let axis_x = info.stagger & TilemapInfo::STAGGER_AXIS_X != 0;
    let first_shifted = info.stagger & TilemapInfo::STAGGER_FIRST_SHIFTED != 0;
    let line = if axis_x { local.x } else { local.y };
    let shifted = (line & 1 == 1) != first_shifted;
    let g = local.as_vec2();
    if axis_x {
        let start = origin + Vec2::new(g.x * (size.x + info.hex_side) * 0.5, -g.y * size.y);
        start
            + if shifted {
                Vec2::new(0.0, -0.5 * size.y)
            } else {
                Vec2::ZERO
            }
    } else {
        let start = origin + Vec2::new(g.x * size.x, -g.y * (size.y + info.hex_side) * 0.5);
        start
            + if shifted {
                Vec2::new(0.5 * size.x, 0.0)
            } else {
                Vec2::ZERO
            }
    }
}

#[test]
fn the_uniform_places_every_cell_at_its_tile_to_local_centre() {
    let tileset = make_tileset(UVec2::new(32, 16));
    let atlas = make_atlas(256, 256);
    let world = Vec2::new(3.0, -7.0);
    for projection in [TilemapProjection::Staggered, TilemapProjection::Hexagonal] {
        for axis in [TilemapStaggerAxis::X, TilemapStaggerAxis::Y] {
            for index in [TilemapStaggerIndex::Odd, TilemapStaggerIndex::Even] {
                for min in [IVec2::ZERO, IVec2::new(-3, 5), IVec2::new(2, -1)] {
                    let tilemap = staggered_map(projection, axis, index, min);
                    let result =
                        prepare_tilemap(entity(), &tilemap, &tileset, &atlas, 0, world, PPU, everywhere()).unwrap();
                    assert_eq!(result.info.projection_kind, projection as u32);
                    assert_eq!(result.info.range_size, [5, 4]);
                    for y in 0..4 {
                        for x in 0..5 {
                            let local = UVec2::new(x, y);
                            let expected = world
                                + tilemap
                                    .tile_to_local((min + local.as_ivec2()).to_script(), &tileset, PPU)
                                    .to_glam();
                            let actual = shader_centre(&result.info, local);
                            assert!(
                                (actual - expected).abs().max_element() < 1e-4,
                                "{projection:?} {axis:?} {index:?} {min:?} {local:?}: {actual:?} != {expected:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn only_hexagonal_layers_carry_a_side_and_only_staggered_ones_carry_stagger_bits() {
    let tileset = make_tileset(UVec2::new(32, 16));
    let atlas = make_atlas(256, 256);
    let prepare = |tilemap: &Tilemap2D| {
        prepare_tilemap(entity(), tilemap, &tileset, &atlas, 0, Vec2::ZERO, PPU, everywhere())
            .unwrap()
            .info
    };
    let hex = staggered_map(
        TilemapProjection::Hexagonal,
        TilemapStaggerAxis::X,
        TilemapStaggerIndex::Odd,
        IVec2::new(1, 0),
    );
    let info = prepare(&hex);
    assert_eq!(info.hex_side, 0.5);
    assert_eq!(
        info.stagger,
        TilemapInfo::STAGGER_AXIS_X | TilemapInfo::STAGGER_FIRST_SHIFTED
    );
    let staggered = staggered_map(
        TilemapProjection::Staggered,
        TilemapStaggerAxis::Y,
        TilemapStaggerIndex::Odd,
        IVec2::ZERO,
    );
    let info = prepare(&staggered);
    assert_eq!(info.hex_side, 0.0);
    assert_eq!(info.stagger, 0);
    let orthogonal = staggered_map(
        TilemapProjection::Orthogonal,
        TilemapStaggerAxis::X,
        TilemapStaggerIndex::Even,
        IVec2::ZERO,
    );
    let info = prepare(&orthogonal);
    assert_eq!((info.hex_side, info.stagger), (0.0, 0));
}

#[test]
fn the_cull_keeps_the_cells_whose_quads_reach_the_viewport() {
    let tileset = make_tileset(UVec2::new(32, 16));
    let atlas = make_atlas(256, 256);
    let tilemap = make_tilemap_in(bounds(0, 0, 40, 40), vec![cell(0); 1600], 0, 0)
        .with_projection(TilemapProjection::Hexagonal)
        .with_hex_side_length(8);
    let viewport = Rect::from_min_max(Vector2::new(10.0, -10.0), Vector2::new(12.0, -9.0));
    let result = prepare_tilemap(entity(), &tilemap, &tileset, &atlas, 0, Vec2::ZERO, PPU, viewport).unwrap();
    let range = result.info.range();
    assert!(range.cell_count() < 40, "the cull drops far cells: {range:?}");
    for y in 0..40 {
        for x in 0..40 {
            let cell = IVec2::new(x, y);
            let outline = tilemap.grid(tileset.tile_size, PPU).outline(cell);
            let touches = outline.iter().any(|point| {
                point.x >= viewport.min().x
                    && point.x <= viewport.max().x
                    && point.y >= viewport.min().y
                    && point.y <= viewport.max().y
            });
            let inside =
                (range.min_x..range.max_x).contains(&(x as u32)) && (range.min_y..range.max_y).contains(&(y as u32));
            assert!(
                !touches || inside,
                "{cell:?} reaches the viewport but is culled from {range:?}"
            );
        }
    }
}

#[test]
fn a_viewport_far_from_a_staggered_layer_draws_nothing() {
    let tileset = make_tileset(UVec2::new(32, 16));
    let atlas = make_atlas(256, 256);
    let tilemap = staggered_map(
        TilemapProjection::Staggered,
        TilemapStaggerAxis::Y,
        TilemapStaggerIndex::Even,
        IVec2::ZERO,
    );
    let viewport = Rect::from_min_max(Vector2::splat(500.0), Vector2::splat(510.0));
    assert!(prepare_tilemap(entity(), &tilemap, &tileset, &atlas, 0, Vec2::ZERO, PPU, viewport).is_none());
}
