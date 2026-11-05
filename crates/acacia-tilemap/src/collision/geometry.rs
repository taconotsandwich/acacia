use acacia_physics2d::Collider2D;
use glam::{UVec2, Vec2};

use crate::tilemap::{
    Projection, TILEMAP_COLLISION_CHUNK_SIZE, Tilemap2D, TilemapCollisionChunk, iso_grid_to_local,
};
use crate::tileset::{TileCollision, Tileset};

use super::merge::{build_solid_mask, greedy_merge_solids};

pub(super) struct GeneratedCollider {
    pub chunk: TilemapCollisionChunk,
    pub position: Vec2,
    pub collider: Collider2D,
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
    tileset: &Tileset,
    ppu: f32,
    chunks: &[TilemapCollisionChunk],
) -> Vec<GeneratedCollider> {
    // Chunks and cells are indexed from the bounds' min cell; every
    // collider shifts by that cell's offset from cell `(0, 0)`.
    let map_size = tilemap.cell_bounds().size().as_uvec2();
    let tile_world_size = Vec2::new(
        tileset.tile_size.x as f32 / ppu,
        tileset.tile_size.y as f32 / ppu,
    );
    let bounds_offset = tilemap
        .projection()
        .cell_offset_local(tilemap.cell_bounds().min(), tile_world_size);
    let mut generated = Vec::new();

    for &chunk in chunks {
        let Some((origin, chunk_size)) = chunk_region(chunk, map_size) else {
            continue;
        };
        let solid_mask = build_solid_mask(tilemap.tiles(), tileset, map_size, origin, chunk_size);
        for rect in greedy_merge_solids(&solid_mask, chunk_size) {
            let x = origin.x + rect.x;
            let y = origin.y + rect.y;
            let (position, collider) =
                full_collider(tilemap.projection(), x, y, rect.w, rect.h, tile_world_size);
            generated.push(GeneratedCollider {
                chunk,
                position: position + bounds_offset,
                collider,
            });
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
                let Some(TileCollision::Shape(points)) = def.collision.as_ref() else {
                    continue;
                };
                let tile_size = tileset.tile_size.as_vec2();
                let vertices = points
                    .iter()
                    .map(|point| {
                        let normalized = [
                            point.x / tile_size.x.max(1.0),
                            point.y / tile_size.y.max(1.0),
                        ];
                        let [x, y] = cell.transform_point(normalized);
                        Vec2::new(x * tile_size.x / ppu, y * tile_size.y / ppu)
                    })
                    .collect();
                let position = match tilemap.projection() {
                    Projection::Orthogonal => Vec2::new(x as f32, y as f32) * tile_world_size,
                    Projection::Isometric => {
                        iso_grid_to_local(Vec2::new(x as f32, y as f32), tile_world_size)
                            - tile_world_size * 0.5
                    }
                };
                generated.push(GeneratedCollider {
                    chunk,
                    position: position + bounds_offset,
                    collider: Collider2D::Polygon { vertices },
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

fn full_collider(
    projection: Projection,
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    tile_world_size: Vec2,
) -> (Vec2, Collider2D) {
    match projection {
        Projection::Orthogonal => {
            let position = Vec2::new(
                (x as f32 + width as f32 * 0.5) * tile_world_size.x,
                (y as f32 + height as f32 * 0.5) * tile_world_size.y,
            );
            let half_extents = Vec2::new(
                width as f32 * 0.5 * tile_world_size.x,
                height as f32 * 0.5 * tile_world_size.y,
            );
            (position, Collider2D::Box { half_extents })
        }
        Projection::Isometric => {
            let min = Vec2::new(x as f32 - 0.5, y as f32 - 0.5);
            let max = min + Vec2::new(width as f32, height as f32);
            let position = iso_grid_to_local((min + max) * 0.5, tile_world_size);
            let vertices = [
                Vec2::new(min.x, min.y),
                Vec2::new(min.x, max.y),
                Vec2::new(max.x, max.y),
                Vec2::new(max.x, min.y),
            ]
            .into_iter()
            .map(|grid| iso_grid_to_local(grid, tile_world_size) - position)
            .collect();
            (position, Collider2D::Polygon { vertices })
        }
    }
}
