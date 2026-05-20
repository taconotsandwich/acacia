//! CPU-side per-frame preparation for one tilemap layer.
//!
//! The render path uses one draw call per tilemap entity. The CPU prep step
//! computes the visible tile range, packs the visible slice of the tile grid
//! into a flat `u32` storage buffer (one entry per visible cell, in
//! row-major order over the half-open `[min_x..max_x, min_y..max_y]`
//! rectangle), and builds a `TilemapInfo` uniform with the geometry the
//! vertex shader needs to position and UV each tile.
//!
//! This module is the pure-logic part of the render path. The GPU buffer
//! upload, bind group construction, and `draw_indexed` call land in the
//! render-plugin commit.

use acacia_loader::Handle;
use acacia_sprite::{Rect2, TextureAtlas};
use glam::Vec2;

use crate::sort::encode_tilemap_sort_key;
use crate::tile_data::EMPTY_TILE;
use crate::tilemap::Tilemap;
use crate::tileset::Tileset;
use crate::visible_range::{visible_tile_range, TileRange};

/// `u32` sentinel emitted into the visible-tile storage buffer for empty
/// cells. The vertex shader skips quads whose `tile_id == EMPTY_TILE_GPU` by
/// emitting a degenerate triangle.
pub const EMPTY_TILE_GPU: u32 = 0xFFFF_FFFF;

/// GPU uniform layout for one tilemap draw call. All fields are pairs of
/// 4-byte scalars (8-byte alignment) and the struct's total size is 48
/// bytes — a multiple of 16, matching wgpu's uniform-buffer alignment
/// requirements and the WGSL `vec2<f32>` / `vec2<u32>` layout used in
/// `shaders/tilemap.wgsl`.
///
/// `tileset_tile_size_px` is in atlas-pixel units (one full tile in the
/// packed atlas, used by the shader to compute the per-cell UV rect).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct TilemapInfo {
    pub origin: [f32; 2],
    pub tile_world_size: [f32; 2],
    pub range_origin: [u32; 2],
    pub range_size: [u32; 2],
    pub atlas_size_px: [f32; 2],
    pub tileset_tile_size_px: [f32; 2],
}

/// One tilemap ready for upload. The render-feature commit consumes this to
/// build the per-draw bind groups and emit the draw call. Sort with
/// `sort_unstable_by_key(|c| c.sort_key)` alongside `CollectedSprite`s.
#[derive(Debug, Clone)]
pub struct CollectedTilemap {
    pub sort_key: u64,
    pub info: TilemapInfo,
    /// Visible-tile storage buffer payload. `tile_buffer.len()` ==
    /// `info.range_size[0] * info.range_size[1]`.
    pub tile_buffer: Vec<u32>,
    /// Atlas this tilemap renders against. Bound to the per-draw atlas slot.
    pub atlas_asset: acacia_core::AssetId,
    /// Per-frame dense atlas index (also encoded into `sort_key`).
    pub atlas_index: u32,
    /// Convenience access to the tileset handle. Re-emitted so the consuming
    /// system doesn't have to look it up again.
    pub tileset: Handle<Tileset>,
}

impl CollectedTilemap {
    /// Visible cell count. Zero for tilemaps whose viewport doesn't intersect
    /// the grid — those drop out of the draw list entirely.
    pub fn visible_cell_count(&self) -> usize {
        self.tile_buffer.len()
    }
}

/// Pure CPU prep: compute the visible range, pack the tile buffer, build the
/// uniform. Returns `None` when the tilemap is degenerate (zero-size grid,
/// zero-size tiles) or when the viewport doesn't intersect the tilemap — the
/// render feature filters these out before issuing a draw call.
///
/// The `world_origin` argument is the tilemap entity's `GlobalTransform2D`
/// position; tilemap rotation/scale are not supported by the spec's
/// visible-range formula and are silently ignored here.
pub fn prepare_tilemap(
    tilemap: &Tilemap,
    tileset: &Tileset,
    atlas: &TextureAtlas,
    atlas_index: u32,
    world_origin: Vec2,
    pixels_per_unit: f32,
    viewport: Rect2,
) -> Option<CollectedTilemap> {
    if tilemap.is_empty() {
        return None;
    }
    let ppu = pixels_per_unit.abs().max(f32::EPSILON);
    let tile_world_size = Vec2::new(
        tileset.tile_size.x as f32 / ppu,
        tileset.tile_size.y as f32 / ppu,
    );
    let range = visible_tile_range(world_origin, tile_world_size, tilemap.size, viewport);
    if range.is_empty() {
        return None;
    }

    let tile_buffer = pack_visible_tiles(tilemap, range);

    let info = TilemapInfo {
        origin: world_origin.into(),
        tile_world_size: tile_world_size.into(),
        range_origin: [range.min_x, range.min_y],
        range_size: [range.width(), range.height()],
        atlas_size_px: [atlas.width.max(1) as f32, atlas.height.max(1) as f32],
        tileset_tile_size_px: [tileset.tile_size.x as f32, tileset.tile_size.y as f32],
    };

    Some(CollectedTilemap {
        sort_key: encode_tilemap_sort_key(tilemap.sort_layer, tilemap.sort_order, atlas_index),
        info,
        tile_buffer,
        atlas_asset: tilemap.tileset.id(),
        atlas_index,
        tileset: tilemap.tileset.clone(),
    })
}

/// Slice the tilemap's row-major `tiles` array along the half-open `range`,
/// producing a flat `Vec<u32>` ordered row-major over the range itself.
/// `None` cells encode to [`EMPTY_TILE_GPU`].
fn pack_visible_tiles(tilemap: &Tilemap, range: TileRange) -> Vec<u32> {
    let capacity = range.cell_count();
    let mut out = Vec::with_capacity(capacity);
    let stride = tilemap.size.x as usize;
    for ty in range.min_y..range.max_y {
        let row_base = ty as usize * stride;
        for tx in range.min_x..range.max_x {
            let cell = tilemap.tiles.get(row_base + tx as usize).copied().flatten();
            let raw = match cell {
                None => EMPTY_TILE_GPU,
                Some(id) if id == EMPTY_TILE => EMPTY_TILE_GPU,
                Some(id) => id as u32,
            };
            out.push(raw);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use glam::UVec2;

    fn make_tileset(tile_size: UVec2) -> Tileset {
        Tileset {
            atlas: Handle::<TextureAtlas>::new(AssetId::new()),
            tile_size,
            tiles: Vec::new(),
        }
    }

    fn make_atlas(width: u32, height: u32) -> TextureAtlas {
        TextureAtlas {
            width,
            height,
            ..Default::default()
        }
    }

    fn make_tilemap(
        size: UVec2,
        tiles: Vec<Option<u16>>,
        sort_layer: u8,
        sort_order: i16,
    ) -> Tilemap {
        Tilemap::with_tiles(
            Handle::<Tileset>::new(AssetId::new()),
            Handle::new(AssetId::new()),
            size,
            sort_layer,
            sort_order,
            tiles,
        )
        .unwrap()
    }

    #[test]
    fn empty_tilemap_yields_no_collected_draw() {
        let tilemap = Tilemap::empty(
            Handle::<Tileset>::new(AssetId::new()),
            Handle::new(AssetId::new()),
            UVec2::ZERO,
            0,
            0,
        );
        let tileset = make_tileset(UVec2::new(16, 16));
        let atlas = make_atlas(256, 256);
        let viewport = Rect2::new(Vec2::splat(-100.0), Vec2::splat(100.0));
        let result = prepare_tilemap(&tilemap, &tileset, &atlas, 0, Vec2::ZERO, 100.0, viewport);
        assert!(result.is_none());
    }

    #[test]
    fn viewport_outside_grid_yields_no_collected_draw() {
        // 4x4 grid at origin, 16px tiles, ppu=100 → tile_world_size = 0.16.
        // Grid occupies world [0, 0.64] x [0, 0.64]. Viewport far to the
        // right shouldn't intersect.
        let tilemap = make_tilemap(UVec2::new(4, 4), vec![Some(0); 16], 0, 0);
        let tileset = make_tileset(UVec2::new(16, 16));
        let atlas = make_atlas(256, 256);
        let viewport = Rect2::new(Vec2::new(10.0, 0.0), Vec2::new(11.0, 1.0));
        let result = prepare_tilemap(&tilemap, &tileset, &atlas, 0, Vec2::ZERO, 100.0, viewport);
        assert!(result.is_none());
    }

    #[test]
    fn full_grid_visible_packs_all_cells_in_row_major_order() {
        let tilemap = make_tilemap(
            UVec2::new(3, 2),
            vec![Some(0), Some(1), Some(2), Some(3), Some(4), Some(5)],
            0,
            0,
        );
        let tileset = make_tileset(UVec2::new(16, 16));
        let atlas = make_atlas(256, 256);
        // Big viewport covers everything.
        let viewport = Rect2::new(Vec2::splat(-100.0), Vec2::splat(100.0));
        let result =
            prepare_tilemap(&tilemap, &tileset, &atlas, 0, Vec2::ZERO, 100.0, viewport).unwrap();
        assert_eq!(result.tile_buffer, vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(result.info.range_origin, [0, 0]);
        assert_eq!(result.info.range_size, [3, 2]);
        assert_eq!(result.visible_cell_count(), 6);
    }

    #[test]
    fn none_cells_encode_to_empty_tile_gpu() {
        let tilemap = make_tilemap(UVec2::new(2, 2), vec![Some(0), None, None, Some(1)], 0, 0);
        let tileset = make_tileset(UVec2::new(16, 16));
        let atlas = make_atlas(256, 256);
        let viewport = Rect2::new(Vec2::splat(-100.0), Vec2::splat(100.0));
        let result =
            prepare_tilemap(&tilemap, &tileset, &atlas, 0, Vec2::ZERO, 100.0, viewport).unwrap();
        assert_eq!(
            result.tile_buffer,
            vec![0, EMPTY_TILE_GPU, EMPTY_TILE_GPU, 1]
        );
    }

    #[test]
    fn partial_viewport_packs_subgrid_in_row_major_order() {
        // 4x4 grid at origin (0, 0), tile_world_size = 1 (using ppu=16,
        // tile_size_px=16). Viewport is [1, 3] x [1, 3] (world), so visible
        // cells are (1, 1), (2, 1), (1, 2), (2, 2). Row-major over the
        // half-open [1..3, 1..3] range produces [t(1,1), t(2,1), t(1,2), t(2,2)].
        let mut tiles = vec![None; 16];
        for cy in 0..4 {
            for cx in 0..4 {
                tiles[cy * 4 + cx] = Some((cy * 10 + cx) as u16);
            }
        }
        let tilemap = make_tilemap(UVec2::new(4, 4), tiles, 0, 0);
        let tileset = make_tileset(UVec2::new(16, 16));
        let atlas = make_atlas(256, 256);
        let viewport = Rect2::new(Vec2::new(1.0, 1.0), Vec2::new(3.0, 3.0));
        let result =
            prepare_tilemap(&tilemap, &tileset, &atlas, 0, Vec2::ZERO, 16.0, viewport).unwrap();
        assert_eq!(result.info.range_origin, [1, 1]);
        assert_eq!(result.info.range_size, [2, 2]);
        assert_eq!(result.tile_buffer, vec![11, 12, 21, 22]);
    }

    #[test]
    fn sort_key_carries_layer_order_atlas() {
        let tilemap = make_tilemap(UVec2::new(1, 1), vec![Some(0)], 4, -2);
        let tileset = make_tileset(UVec2::new(16, 16));
        let atlas = make_atlas(256, 256);
        let viewport = Rect2::new(Vec2::splat(-100.0), Vec2::splat(100.0));
        let result =
            prepare_tilemap(&tilemap, &tileset, &atlas, 9, Vec2::ZERO, 100.0, viewport).unwrap();
        let expected = acacia_sprite::sort_key::encode(4, false, -2, 9, 0);
        assert_eq!(result.sort_key, expected);
        assert_eq!(result.atlas_index, 9);
    }

    #[test]
    fn info_uniform_carries_atlas_and_tile_dimensions() {
        let tilemap = make_tilemap(UVec2::new(2, 2), vec![Some(0); 4], 0, 0);
        let tileset = make_tileset(UVec2::new(24, 32));
        let atlas = make_atlas(512, 256);
        let viewport = Rect2::new(Vec2::splat(-100.0), Vec2::splat(100.0));
        let result = prepare_tilemap(
            &tilemap,
            &tileset,
            &atlas,
            0,
            Vec2::new(5.0, -3.0),
            100.0,
            viewport,
        )
        .unwrap();
        assert_eq!(result.info.origin, [5.0, -3.0]);
        assert!((result.info.tile_world_size[0] - 0.24).abs() < 1e-6);
        assert!((result.info.tile_world_size[1] - 0.32).abs() < 1e-6);
        assert_eq!(result.info.atlas_size_px, [512.0, 256.0]);
        assert_eq!(result.info.tileset_tile_size_px, [24.0, 32.0]);
    }
}
