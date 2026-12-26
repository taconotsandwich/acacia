use glam::Vec2;
#[cfg(feature = "navigation-2d")]
use glam::{IVec2, UVec2};

use crate::TileCell2D;
#[cfg(feature = "navigation-2d")]
use crate::tile_merge::greedy_merge_solids;
use acacia_tilemap_core::engine::{GridKind, GridLayout};
use acacia_tilemap_core::iso_grid_to_local;

/// Whether a rectangular run of cells covers one convex polygon, so runs
/// merge: the square and isometric grids, whose rows and columns are
/// straight. Staggered and hexagonal cells keep one shape each.
pub(crate) fn merges_runs(layout: &GridLayout) -> bool {
    matches!(layout.kind(), GridKind::Square | GridKind::Isometric)
}

/// Tilemap-local corners, counter-clockwise, of the run of cells from cell
/// `min` spanning `size` cells, on a layout that [`merges_runs`]: a
/// rectangle on the square grid, a parallelogram on the isometric one.
pub(crate) fn run_points(layout: &GridLayout, min: Vec2, size: Vec2) -> Vec<Vec2> {
    let tile_world_size = layout.size();
    if layout.kind() == GridKind::Isometric {
        let min = min - Vec2::splat(0.5);
        let max = min + size;
        return [min, Vec2::new(min.x, max.y), max, Vec2::new(max.x, min.y)]
            .into_iter()
            .map(|point| iso_grid_to_local(point, tile_world_size))
            .collect();
    }
    let min = min * tile_world_size;
    let max = min + size * tile_world_size;
    vec![min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)]
}

/// Tilemap-local outlines covering the set cells of `mask`, a row-major
/// grid `size` cells big whose first cell is `min`: one per merged run on a
/// layout that [`merges_runs`], else one per cell.
#[cfg(feature = "navigation-2d")]
pub(crate) fn mask_outlines(layout: &GridLayout, mask: &[bool], size: UVec2, min: IVec2) -> Vec<Vec<Vec2>> {
    if merges_runs(layout) {
        return greedy_merge_solids(mask, size)
            .into_iter()
            .map(|rect| {
                run_points(
                    layout,
                    min.as_vec2() + Vec2::new(rect.x as f32, rect.y as f32),
                    Vec2::new(rect.w as f32, rect.h as f32),
                )
            })
            .collect();
    }
    let width = size.x.max(1) as usize;
    mask.iter()
        .enumerate()
        .filter(|&(_, &set)| set)
        .map(|(index, _)| layout.outline(min + IVec2::new((index % width) as i32, (index / width) as i32)))
        .collect()
}

/// A tile's authored shape points, in tileset pixels from the min corner of
/// its cell's bounding box ([`GridLayout::corner`]), in world units with the
/// cell's flips applied.
pub(crate) fn shape_points(cell: TileCell2D, points: &[Vec2], tile_size: Vec2, ppu: f32) -> Vec<Vec2> {
    points
        .iter()
        .map(|point| {
            let normalized = [point.x / tile_size.x.max(1.0), point.y / tile_size.y.max(1.0)];
            let [x, y] = cell.transform_point(normalized);
            Vec2::new(x * tile_size.x / ppu, y * tile_size.y / ppu)
        })
        .collect()
}
