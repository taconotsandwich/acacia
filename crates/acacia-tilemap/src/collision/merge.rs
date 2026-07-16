use glam::UVec2;

use crate::tileset::{TileCollision, Tileset};

pub(super) fn build_solid_mask(tiles: &[Option<u16>], tileset: &Tileset, size: UVec2) -> Vec<bool> {
    let mut mask = vec![false; (size.x as usize).saturating_mul(size.y as usize)];
    for (i, slot) in tiles.iter().enumerate() {
        let Some(id) = *slot else { continue };
        let Some(def) = tileset.tiles.get(id as usize) else {
            continue;
        };
        if matches!(def.collision, Some(TileCollision::Full)) {
            mask[i] = true;
        }
    }
    mask
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct TileRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

pub(super) fn greedy_merge_solids(solid: &[bool], size: UVec2) -> Vec<TileRect> {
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
