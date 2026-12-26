use acacia_physics2d::ColliderShape2D;
use glam::{IVec2, UVec2, Vec2};

use crate::tilemap::{TILEMAP_COLLISION_CHUNK_SIZE, Tilemap2D, TilemapCollisionChunk};
use crate::tileset::{TileCollision2D, Tileset2D};
use acacia_tilemap_core::engine::{GridKind, GridLayout};

use crate::tile_geometry::{merges_runs, run_points, shape_points};
use crate::tile_merge::{build_solid_mask, greedy_merge_solids};

pub(super) struct GeneratedCollider {
    pub chunk: TilemapCollisionChunk,
    pub position: Vec2,
    pub shape: ColliderShape2D,
}

pub(super) fn chunks_for_size(size: UVec2) -> Vec<TilemapCollisionChunk> {
    let width = size.x.div_ceil(TILEMAP_COLLISION_CHUNK_SIZE);
    let height = size.y.div_ceil(TILEMAP_COLLISION_CHUNK_SIZE);
    let mut chunks = Vec::with_capacity((width as usize).saturating_mul(height as usize));
    for y in 0..height {
        for x in 0..width {
            chunks.push(TilemapCollisionChunk { x, y });
        }
    }
    chunks
}

pub(super) fn generate_colliders(
    tilemap: &Tilemap2D,
    tileset: &Tileset2D,
    ppu: f32,
    chunks: &[TilemapCollisionChunk],
) -> Vec<GeneratedCollider> {
    // Chunks and cells are indexed from the bounds' min cell. Merged runs
    // are placed from it and shift by that cell's offset from cell `(0, 0)`;
    // every other shape sits at its own cell.
    let map_size = tilemap.cell_bounds().size().as_uvec2();
    let min = tilemap.cell_bounds().min();
    let layout = tilemap.grid(tileset.tile_size(), ppu);
    let bounds_offset = layout.offset(min);
    let mut generated = Vec::new();

    for &chunk in chunks {
        let Some((origin, chunk_size)) = chunk_region(chunk, map_size) else {
            continue;
        };
        let solid_mask = build_solid_mask(tilemap.tiles(), tileset, map_size, origin, chunk_size);
        if merges_runs(&layout) {
            for rect in greedy_merge_solids(&solid_mask, chunk_size) {
                let x = origin.x + rect.x;
                let y = origin.y + rect.y;
                let (position, shape) = full_shape(&layout, x, y, rect.w, rect.h);
                generated.push(GeneratedCollider {
                    chunk,
                    position: position + bounds_offset,
                    shape,
                });
            }
        } else {
            for (index, _) in solid_mask.iter().enumerate().filter(|&(_, &solid)| solid) {
                let local = origin + UVec2::new(index as u32 % chunk_size.x, index as u32 / chunk_size.x);
                let cell = min + local.as_ivec2();
                let position = layout.center(cell);
                let vertices = layout.outline(cell).into_iter().map(|point| point - position).collect();
                generated.push(GeneratedCollider {
                    chunk,
                    position,
                    shape: ColliderShape2D::Polygon { vertices },
                });
            }
        }

        for y in origin.y..origin.y + chunk_size.y {
            for x in origin.x..origin.x + chunk_size.x {
                let index = (y as usize) * map_size.x as usize + x as usize;
                let Some(cell) = tilemap.tiles().get(index).copied() else {
                    continue;
                };
                let Some(tile_id) = cell.tile_id() else {
                    continue;
                };
                let Some(def) = tileset.tiles.get(tile_id as usize) else {
                    continue;
                };
                let Some(TileCollision2D::Shape(points)) = def.collision.as_ref() else {
                    continue;
                };
                let tile_size = tileset.tile_size().as_vec2();
                let vertices = shape_points(cell, points, tile_size, ppu);
                let position = layout.corner(min + IVec2::new(x as i32, y as i32));
                generated.push(GeneratedCollider {
                    chunk,
                    position,
                    shape: ColliderShape2D::Polygon { vertices },
                });
            }
        }
    }

    generated
}

fn chunk_region(chunk: TilemapCollisionChunk, map_size: UVec2) -> Option<(UVec2, UVec2)> {
    let (min_x, min_y) = chunk.min_tile();
    if min_x >= map_size.x || min_y >= map_size.y {
        return None;
    }
    let origin = UVec2::new(min_x, min_y);
    let size = UVec2::new(
        (map_size.x - min_x).min(TILEMAP_COLLISION_CHUNK_SIZE),
        (map_size.y - min_y).min(TILEMAP_COLLISION_CHUNK_SIZE),
    );
    Some((origin, size))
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
        return (position, ColliderShape2D::Box { half_extents });
    }
    let points = run_points(
        layout,
        Vec2::new(x as f32, y as f32),
        Vec2::new(width as f32, height as f32),
    );
    let position = (points[0] + points[2]) * 0.5;
    let vertices = points.into_iter().map(|point| point - position).collect();
    (position, ColliderShape2D::Polygon { vertices })
}
