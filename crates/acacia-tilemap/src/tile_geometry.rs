use glam::Vec2;

use crate::TileCell;
use crate::tilemap::{Projection, iso_grid_to_local};

pub(crate) fn rectangle_points(
    projection: Projection,
    min: Vec2,
    size: Vec2,
    tile_world_size: Vec2,
) -> Vec<Vec2> {
    match projection {
        Projection::Orthogonal => {
            let min = min * tile_world_size;
            let max = min + size * tile_world_size;
            vec![min, Vec2::new(max.x, min.y), max, Vec2::new(min.x, max.y)]
        }
        Projection::Isometric => {
            let min = min - Vec2::splat(0.5);
            let max = min + size;
            [min, Vec2::new(min.x, max.y), max, Vec2::new(max.x, min.y)]
                .into_iter()
                .map(|point| iso_grid_to_local(point, tile_world_size))
                .collect()
        }
    }
}

pub(crate) fn shape_origin(projection: Projection, cell: Vec2, tile_world_size: Vec2) -> Vec2 {
    match projection {
        Projection::Orthogonal => cell * tile_world_size,
        Projection::Isometric => iso_grid_to_local(cell, tile_world_size) - tile_world_size * 0.5,
    }
}

pub(crate) fn shape_points(
    cell: TileCell,
    points: &[Vec2],
    tile_size: Vec2,
    ppu: f32,
) -> Vec<Vec2> {
    points
        .iter()
        .map(|point| {
            let normalized = [
                point.x / tile_size.x.max(1.0),
                point.y / tile_size.y.max(1.0),
            ];
            let [x, y] = cell.transform_point(normalized);
            Vec2::new(x * tile_size.x / ppu, y * tile_size.y / ppu)
        })
        .collect()
}
