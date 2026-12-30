#![cfg(any(feature = "physics-2d", feature = "navigation-2d", feature = "lighting-2d", test))]

use glam::UVec2;

#[cfg(any(feature = "physics-2d", feature = "navigation-2d", feature = "lighting-2d"))]
use crate::tile_data::TileCell2D;
#[cfg(any(feature = "physics-2d", feature = "navigation-2d"))]
use crate::tileset::TileCollision2D;
#[cfg(any(feature = "physics-2d", feature = "navigation-2d", feature = "lighting-2d"))]
use crate::tileset::{TileDef2D, Tileset2D};

#[cfg(any(feature = "physics-2d", feature = "navigation-2d", feature = "lighting-2d"))]
pub(crate) fn build_solid_mask_where(
    tiles: &[TileCell2D],
    tileset: &Tileset2D,
    map_size: UVec2,
    origin: UVec2,
    size: UVec2,
    mut is_solid: impl FnMut(&TileDef2D) -> bool,
) -> Vec<bool> {
    let mut mask = vec![false; (size.x as usize).saturating_mul(size.y as usize)];
    for y in 0..size.y {
        for x in 0..size.x {
            let map_index = ((origin.y + y) as usize) * map_size.x as usize + (origin.x + x) as usize;
            let Some(id) = tiles.get(map_index).and_then(|cell| cell.tile_id()) else {
                continue;
            };
            let Some(def) = tileset.tiles.get(id as usize) else {
                continue;
            };
            if is_solid(def) {
                mask[(y as usize) * size.x as usize + x as usize] = true;
            }
        }
    }
    mask
}

#[cfg(any(feature = "physics-2d", feature = "navigation-2d"))]
pub(crate) fn build_solid_mask(
    tiles: &[TileCell2D],
    tileset: &Tileset2D,
    map_size: UVec2,
    origin: UVec2,
    size: UVec2,
) -> Vec<bool> {
    build_solid_mask_where(tiles, tileset, map_size, origin, size, |def| {
        matches!(def.collision, Some(TileCollision2D::Full))
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TileRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

pub(crate) fn greedy_merge_solids(solid: &[bool], size: UVec2) -> Vec<TileRect> {
    if size.x == 0 || size.y == 0 {
        return Vec::new();
    }
    let stride = size.x as usize;
    let mut visited = vec![false; solid.len()];
    let mut out: Vec<TileRect> = Vec::new();

    for y in 0..size.y {
        for x in 0..size.x {
            let idx = (y as usize) * stride + x as usize;
            if visited[idx] || !solid[idx] {
                continue;
            }

            let mut w = 1u32;
            while x + w < size.x {
                let i = (y as usize) * stride + (x + w) as usize;
                if !solid[i] || visited[i] {
                    break;
                }
                w += 1;
            }

            let mut h = 1u32;
            'expand_down: while y + h < size.y {
                let row = y + h;
                for dx in 0..w {
                    let i = (row as usize) * stride + (x + dx) as usize;
                    if !solid[i] || visited[i] {
                        break 'expand_down;
                    }
                }
                h += 1;
            }

            for dy in 0..h {
                for dx in 0..w {
                    visited[((y + dy) as usize) * stride + (x + dx) as usize] = true;
                }
            }
            out.push(TileRect { x, y, w, h });
        }
    }
    out
}

#[cfg(test)]
#[path = "tests/tile_merge.rs"]
mod tests;
