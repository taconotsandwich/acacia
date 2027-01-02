use acacia_core::engine::{ToGlam, ToScript};
use acacia_physics2d::ColliderShape2D;
use glam::{IVec2, UVec2, Vec2};

use crate::tile_data::TileCell2D;
use crate::tilemap::{Tilemap2D, TilemapCollisionChunk};
use crate::tileset::{TileCollision2D, Tileset2D};
use acacia_tilemap_core::engine::{GridKind, GridLayout};

use crate::tile_geometry::{merges_runs, run_points, shape_points};
use crate::tile_merge::{build_solid_mask, greedy_merge_solids};

/// The tiles one collider is built from. With the same collider
/// dependencies, equal sources give equal colliders.
///
/// Cells are counted from the bounds' min cell, as chunks are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ColliderSource {
    /// A run of `TileCollision2D::Full` cells, a single one on a layout that
    /// does not merge runs.
    Solid { min: UVec2, size: UVec2 },
    /// One cell with a shape of its own, and its flips.
    Shape { cell: UVec2, tile: TileCell2D },
}

impl ColliderSource {
    /// Where the source stands in [`chunk_sources`], which lists at most one
    /// source per place.
    pub(super) fn order(&self) -> (bool, u32, u32) {
        match self {
            Self::Solid { min, .. } => (false, min.y, min.x),
            Self::Shape { cell, .. } => (true, cell.y, cell.x),
        }
    }
}

pub(super) fn chunks_for_size(size: UVec2) -> Vec<TilemapCollisionChunk> {
    TilemapCollisionChunk::chunks_for_size(size)
}

/// What the colliders of `chunk` are built from, in [`ColliderSource::order`].
pub(super) fn chunk_sources(
    tilemap: &Tilemap2D,
    tileset: &Tileset2D,
    layout: &GridLayout,
    chunk: TilemapCollisionChunk,
) -> Vec<ColliderSource> {
    let map_size = tilemap.cell_bounds().size().to_glam().as_uvec2();
    let Some((origin, chunk_size)) = chunk.region(map_size) else {
        return Vec::new();
    };
    let solid_mask = build_solid_mask(tilemap.tiles(), tileset, map_size, origin, chunk_size);
    let mut sources: Vec<ColliderSource> = if merges_runs(layout) {
        greedy_merge_solids(&solid_mask, chunk_size)
            .into_iter()
            .map(|rect| ColliderSource::Solid {
                min: origin + UVec2::new(rect.x, rect.y),
                size: UVec2::new(rect.w, rect.h),
            })
            .collect()
    } else {
        let solid = solid_mask.iter().enumerate().filter(|&(_, &solid)| solid);
        solid
            .map(|(index, _)| ColliderSource::Solid {
                min: origin + UVec2::new(index as u32 % chunk_size.x, index as u32 / chunk_size.x),
                size: UVec2::ONE,
            })
            .collect()
    };

    for y in origin.y..origin.y + chunk_size.y {
        for x in origin.x..origin.x + chunk_size.x {
            let index = (y as usize) * map_size.x as usize + x as usize;
            let Some(tile) = tilemap.tiles().get(index).copied() else {
                continue;
            };
            if custom_shape(tileset, tile).is_some() {
                sources.push(ColliderSource::Shape {
                    cell: UVec2::new(x, y),
                    tile,
                });
            }
        }
    }
    sources
}

/// The points of a tile with a collision shape of its own.
fn custom_shape(tileset: &Tileset2D, tile: TileCell2D) -> Option<&[Vec2]> {
    let def = tileset.tiles.get(tile.tile_id()? as usize)?;
    match def.collision.as_ref()? {
        TileCollision2D::Shape(points) => Some(points),
        _ => None,
    }
}

/// The position and shape of the collider `source` stands for on a tilemap
/// whose bounds start at cell `min`.
pub(super) fn build_collider(
    source: &ColliderSource,
    tileset: &Tileset2D,
    layout: &GridLayout,
    min: IVec2,
    ppu: f32,
) -> (Vec2, ColliderShape2D) {
    match *source {
        // Merged runs are placed from the bounds' min cell and shift by that
        // cell's offset from cell `(0, 0)`; every other shape sits at its
        // own cell.
        ColliderSource::Solid { min: run, size } if merges_runs(layout) => {
            let (position, shape) = full_shape(layout, run.x, run.y, size.x, size.y);
            (position + layout.offset(min), shape)
        }
        ColliderSource::Solid { min: cell, .. } => {
            let cell = min + cell.as_ivec2();
            let position = layout.center(cell);
            let vertices = layout
                .outline(cell)
                .into_iter()
                .map(|point| (point - position).to_script())
                .collect();
            (position, ColliderShape2D::polygon(vertices))
        }
        ColliderSource::Shape { cell, tile } => {
            let points = custom_shape(tileset, tile).unwrap_or_default();
            let tile_size = tileset.tile_size().to_glam().as_vec2();
            let vertices = shape_points(tile, points, tile_size, ppu);
            (
                layout.corner(min + cell.as_ivec2()),
                ColliderShape2D::polygon(vertices.to_script()),
            )
        }
    }
}

/// The merged shape of the run of `width` by `height` cells from local cell
/// `(x, y)`, on a layout that merges runs: a box on the square grid, a
/// parallelogram on the isometric one.
fn full_shape(layout: &GridLayout, x: u32, y: u32, width: u32, height: u32) -> (Vec2, ColliderShape2D) {
    let tile_world_size = layout.size();
    if layout.kind() == GridKind::Square {
        let position = Vec2::new(
            (x as f32 + width as f32 * 0.5) * tile_world_size.x,
            (y as f32 + height as f32 * 0.5) * tile_world_size.y,
        );
        let half_extents = Vec2::new(
            width as f32 * 0.5 * tile_world_size.x,
            height as f32 * 0.5 * tile_world_size.y,
        );
        return (position, ColliderShape2D::box_shape(half_extents.to_script()));
    }
    let points = run_points(
        layout,
        Vec2::new(x as f32, y as f32),
        Vec2::new(width as f32, height as f32),
    );
    let position = (points[0] + points[2]) * 0.5;
    let vertices = points.into_iter().map(|point| (point - position).to_script()).collect();
    (position, ColliderShape2D::polygon(vertices))
}
