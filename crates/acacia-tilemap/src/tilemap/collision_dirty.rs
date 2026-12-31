use std::sync::Arc;

use acacia_core::{AssetId, RectInt};
use acacia_tilemap_core::engine::GridKind;
use glam::UVec2;

use crate::tilemap::Tilemap2D;
use crate::tileset::Tileset2D;

pub const TILEMAP_COLLISION_CHUNK_SIZE: u32 = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TilemapCollisionChunk {
    pub x: u32,
    pub y: u32,
}

impl TilemapCollisionChunk {
    pub const fn from_tile(x: u32, y: u32) -> Self {
        Self {
            x: x / TILEMAP_COLLISION_CHUNK_SIZE,
            y: y / TILEMAP_COLLISION_CHUNK_SIZE,
        }
    }

    pub(crate) const fn min_tile(self) -> (u32, u32) {
        (
            self.x.saturating_mul(TILEMAP_COLLISION_CHUNK_SIZE),
            self.y.saturating_mul(TILEMAP_COLLISION_CHUNK_SIZE),
        )
    }

    pub(crate) fn chunks_for_size(size: UVec2) -> Vec<Self> {
        let width = size.x.div_ceil(TILEMAP_COLLISION_CHUNK_SIZE);
        let height = size.y.div_ceil(TILEMAP_COLLISION_CHUNK_SIZE);
        let mut chunks = Vec::with_capacity((width as usize).saturating_mul(height as usize));
        for y in 0..height {
            for x in 0..width {
                chunks.push(Self { x, y });
            }
        }
        chunks
    }

    pub(crate) fn region(self, map_size: UVec2) -> Option<(UVec2, UVec2)> {
        let (min_x, min_y) = self.min_tile();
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
}

/// Non-tile inputs shared by per-chunk generators (physics colliders and 2D
/// shadow occluders). Any mismatch forces a full rebuild across all chunks.
#[derive(Debug, Clone)]
pub(crate) struct TilemapChunkDependencies {
    tileset_id: AssetId,
    tileset: Arc<Tileset2D>,
    tile_size: UVec2,
    bounds: RectInt,
    grid: GridKind,
    hex_side_length: u32,
    ppu_bits: u32,
    history: u64,
}

impl TilemapChunkDependencies {
    pub(crate) fn new(tilemap: &Tilemap2D, tileset: Arc<Tileset2D>, ppu: f32) -> Self {
        Self {
            tileset_id: tilemap.tileset().id(),
            tile_size: tileset.tile_size(),
            tileset,
            bounds: tilemap.cell_bounds(),
            grid: tilemap.grid_kind(),
            hex_side_length: tilemap.hex_side_length(),
            ppu_bits: ppu.to_bits(),
            history: tilemap.chunk_history(),
        }
    }

    pub(crate) fn matches(&self, tilemap: &Tilemap2D, tileset: &Arc<Tileset2D>, ppu: f32) -> bool {
        self.tileset_id == tilemap.tileset().id()
            && Arc::ptr_eq(&self.tileset, tileset)
            && self.tile_size == tileset.tile_size()
            && self.bounds == tilemap.cell_bounds()
            && self.grid == tilemap.grid_kind()
            && self.hex_side_length == tilemap.hex_side_length()
            && self.ppu_bits == ppu.to_bits()
            && self.history == tilemap.chunk_history()
    }
}

#[cfg(test)]
#[path = "../tests/tilemap/collision_dirty/mod.rs"]
mod tests;
