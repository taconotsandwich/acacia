//! CPU-side per-frame preparation for the tilemap render path.
//!
//! Two layers:
//! - [`prepare_tilemap`] — pure function, one tilemap layer at a time:
//!   visible-range cull, pack visible-cell slice into a flat cell storage
//!   buffer (row-major over the half-open `[min_x..max_x, min_y..max_y]`
//!   rectangle), build the `TilemapInfo` uniform, derive a sort key. No
//!   World access; trivially unit-testable.
//! - [`prepare_tilemap_frame_system`] — `PreRender` system, runs over the
//!   whole World: picks the active `Camera2D`, walks every entity with
//!   `Tilemap2D + GlobalTransform2D`, drives `prepare_tilemap` for each, and
//!   stores the sorted result in the [`TilemapPreparedFrame`] resource.
//!
//! The downstream GPU work — uniform/storage buffer upload, atlas bind
//! group construction, and `draw` emission — lives in
//! [`crate::render_contributor::TILEMAP_DRAW_CONTRIBUTOR`] and consumes the
//! prepared frame each graph execute.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use acacia_core::{AssetId, Resource, TypedComponentTypeId};
use acacia_ecs::transform2d::GlobalTransform2D;
use acacia_ecs::world::World;
use acacia_gpu::TextureHandle;
use acacia_loader::{AssetServer, Handle};
use acacia_render2d::{Rect2, SpriteAtlasTextures, TextureAtlas, camera2d::PixelsPerUnit};
use bytemuck::{Pod, Zeroable};
use glam::Vec2;

use crate::sort::encode_tilemap_sort_key;
use crate::tile_data::TileCell;
use crate::tilemap::{Projection, Tilemap2D};
use crate::tileset::{Tileset, canonical_tileset_handle};
use crate::visible_range::{TileRange, visible_tile_range, visible_tile_range_iso};

/// GPU uniform layout for one tilemap draw call.
///
/// Per-tile UV rects are uploaded separately as a storage-buffer table
/// indexed by tile id (see [`CollectedTilemap::tile_uvs`]). Per-cell grid
/// coordinates are uploaded separately as well for isometric layers (see
/// [`CollectedTilemap::cell_coords`]); orthogonal layers derive cell coords
/// from `range_origin` + `tile_index` in the shader.
///
/// Total size: 48 bytes (a multiple of 16, satisfying wgpu's uniform-buffer
/// alignment requirements). Fields are pairs of 4-byte scalars or scalars
/// themselves; no padding required.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default, Pod, Zeroable)]
pub struct TilemapInfo {
    pub origin: [f32; 2],
    pub tile_world_size: [f32; 2],
    pub range_origin: [u32; 2],
    pub range_size: [u32; 2],
    pub atlas_size_px: [f32; 2],
    /// Number of valid entries in the per-tile UV table. Set to
    /// `tileset.tiles.len()` so the shader can range-check `tile_id` before
    /// indexing; tiles >= this value render as empty.
    pub tile_uv_count: u32,
    /// Projection mode: `0 = Orthogonal`, `1 = Isometric`. Matches
    /// [`Projection`] (cast via `as u32`). The shader branches on this to
    /// pick the world-placement formula and the cell-coordinate source.
    pub projection_kind: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TilemapUploadKeys {
    pub info: TilemapInfoKey,
    pub tiles: TilemapTilesKey,
    pub tile_uvs: TilemapLookupTableKey,
    pub cell_coords: TilemapCellCoordsKey,
    pub tile_geom: TilemapGeometryTableKey,
}

impl TilemapUploadKeys {
    /// Keys for a tilemap drawn with its tileset's unanimated lookup tables
    /// (`animation_step` 0). [`prepare_tilemap_frame_system`] swaps in the
    /// animated tables' keys for tilesets with animated tiles.
    pub fn from_info(
        info: &TilemapInfo,
        tilemap_revision: u64,
        tileset: AssetId,
        atlas: AssetId,
        tile_count: u32,
    ) -> Self {
        let tile_world_size = [
            info.tile_world_size[0].to_bits(),
            info.tile_world_size[1].to_bits(),
        ];
        let atlas_size_px = [
            info.atlas_size_px[0].to_bits(),
            info.atlas_size_px[1].to_bits(),
        ];
        Self {
            info: TilemapInfoKey {
                origin: [info.origin[0].to_bits(), info.origin[1].to_bits()],
                tile_world_size,
                range_origin: info.range_origin,
                range_size: info.range_size,
                atlas_size_px,
                tile_uv_count: info.tile_uv_count,
                projection_kind: info.projection_kind,
            },
            tiles: TilemapTilesKey {
                tilemap_revision,
                range_origin: info.range_origin,
                range_size: info.range_size,
                projection_kind: info.projection_kind,
            },
            tile_uvs: TilemapLookupTableKey {
                tileset,
                atlas,
                atlas_size_px,
                tile_count,
                animation_step: 0,
            },
            cell_coords: TilemapCellCoordsKey {
                range_origin: info.range_origin,
                range_size: info.range_size,
                projection_kind: info.projection_kind,
            },
            tile_geom: TilemapGeometryTableKey {
                tileset,
                tile_world_size,
                tile_count,
                animation_step: 0,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TilemapInfoKey {
    pub origin: [u32; 2],
    pub tile_world_size: [u32; 2],
    pub range_origin: [u32; 2],
    pub range_size: [u32; 2],
    pub atlas_size_px: [u32; 2],
    pub tile_uv_count: u32,
    pub projection_kind: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TilemapTilesKey {
    pub tilemap_revision: u64,
    pub range_origin: [u32; 2],
    pub range_size: [u32; 2],
    pub projection_kind: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TilemapLookupTableKey {
    pub tileset: AssetId,
    pub atlas: AssetId,
    pub atlas_size_px: [u32; 2],
    pub tile_count: u32,
    /// Tile animation frames the table resolves: 0 for the tileset's
    /// unanimated table, otherwise a value that changes exactly when an
    /// animated tile's drawn frame changes.
    pub animation_step: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TilemapCellCoordsKey {
    pub range_origin: [u32; 2],
    pub range_size: [u32; 2],
    pub projection_kind: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TilemapGeometryTableKey {
    pub tileset: AssetId,
    pub tile_world_size: [u32; 2],
    pub tile_count: u32,
    /// See [`TilemapLookupTableKey::animation_step`].
    pub animation_step: u64,
}

/// One tilemap ready for upload. The render-feature commit consumes this to
/// build the per-draw bind groups and emit the draw call. Sort with
/// `sort_unstable_by_key(|c| c.sort_key)` alongside `CollectedSprite`s.
#[derive(Debug, Clone)]
pub struct CollectedTilemap {
    pub sort_key: u128,
    pub info: TilemapInfo,
    /// Visible-tile storage buffer payload, one `[tile_id, flags]` pair per
    /// visible cell in draw order. For orthogonal layers this is row-major over the
    /// `range_origin..range_size` bbox. For isometric layers cells are
    /// sorted back-to-front (lower `grid_x + grid_y` first) so painter's
    /// blending produces the correct overlap; the parallel
    /// [`cell_coords`](Self::cell_coords) buffer carries the per-cell grid
    /// coordinates the shader needs to position the quad.
    pub tile_buffer: Arc<[[u32; 2]]>,
    /// Per-cell grid coordinates for isometric layers, ordered to match
    /// [`tile_buffer`](Self::tile_buffer). Entry `i` is
    /// `[grid_x, grid_y]` of the cell whose tile id is `tile_buffer[i]`.
    /// Orthogonal layers leave this padded to a single zero entry — wgpu
    /// storage buffers cannot be zero-sized — and the shader derives cell
    /// coords from `range_origin` + `tile_index` instead.
    pub cell_coords: Arc<[[u32; 2]]>,
    /// Per-tile UV table, indexed by tile id. Each entry is
    /// `[u_min, v_min, u_max, v_max]` in normalized atlas coordinates
    /// (`sprite_rect / atlas_size`). The shader looks up the rect for each
    /// visible cell's `tile_id` and interpolates across the quad corners.
    /// An animated tile's entry is the rect of its current frame's tile (see
    /// [`TileDef::animation`](crate::tileset::TileDef::animation)).
    ///
    /// Tile ids `>= info.tile_uv_count` are treated as empty by the shader,
    /// so this slice is always non-empty (padded with a single zero entry
    /// when the source tileset has no tile defs) — wgpu storage buffers
    /// cannot be zero-sized.
    pub tile_uvs: Arc<[[f32; 4]]>,
    /// Per-tile quad-geometry table, indexed by tile id in lockstep with
    /// [`tile_uvs`](Self::tile_uvs) (same length, same zero-entry padding
    /// rule). Each entry is `[anchor_off_x, anchor_off_y, world_w, world_h]`
    /// in world units: the quad's world size (sprite rect scaled by the
    /// cell's world-per-pixel ratio) and the offset of the tile's anchor
    /// pixel from the quad's top-left corner. The shader pins the anchor to
    /// the cell centre:
    /// `world_pos = centre + (corner.x * world_w - anchor_off_x,
    ///                        (corner.y - 1) * world_h + anchor_off_y)`.
    /// For a centred anchor on a cell-sized rect this reduces to the classic
    /// `centre + (corner - 0.5) * tile_world_size` quad. An animated tile's
    /// entry, like its UV entry, is its current frame tile's.
    pub tile_geom: Arc<[[f32; 4]]>,
    /// Stable metadata keys for each GPU upload buffer. These let the render
    /// upload path skip unchanged buffers without hashing large payloads.
    pub upload_keys: TilemapUploadKeys,
    /// Atlas this tilemap renders against. Bound to the per-draw atlas slot.
    pub atlas_asset: acacia_core::AssetId,
    /// GPU texture handle for the atlas. `None` means the atlas asset is
    /// loaded but its texture upload hasn't completed; the render feature
    /// skips draws in this case (mirrors `acacia-render2d::CollectedSprite`).
    pub atlas_texture: Option<TextureHandle>,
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

struct TilemapPreparation<'a> {
    tilemap: &'a Tilemap2D,
    tileset: &'a Tileset,
    atlas: &'a TextureAtlas,
    atlas_index: u32,
    world_origin: Vec2,
    pixels_per_unit: f32,
    tilemap_revision: u64,
}

struct TilemapPreparedTables {
    range: TileRange,
    tile_geom: Arc<[[f32; 4]]>,
    tile_uvs: Arc<[[f32; 4]]>,
}

/// Pure CPU prep: compute the visible range, pack the tile buffer, build the
/// uniform. Returns `None` when the tilemap is degenerate (zero-size grid,
/// zero-size tiles) or when the viewport doesn't intersect the tilemap — the
/// render feature filters these out before issuing a draw call.
///
/// The `world_origin` argument is the tilemap entity's `GlobalTransform2D`
/// position; tilemap rotation/scale are not supported by the spec's
/// visible-range formula and are silently ignored here.
///
/// Every tile draws its own image: tile animation needs the shared clock, so
/// [`prepare_tilemap_frame_system`] resolves it.
pub fn prepare_tilemap(
    tilemap: &Tilemap2D,
    tileset: &Tileset,
    atlas: &TextureAtlas,
    atlas_index: u32,
    world_origin: Vec2,
    pixels_per_unit: f32,
    viewport: Rect2,
) -> Option<CollectedTilemap> {
    prepare_tilemap_with_revision(
        TilemapPreparation {
            tilemap,
            tileset,
            atlas,
            atlas_index,
            world_origin,
            pixels_per_unit,
            tilemap_revision: 0,
        },
        viewport,
    )
}

fn prepare_tilemap_with_revision(
    preparation: TilemapPreparation<'_>,
    viewport: Rect2,
) -> Option<CollectedTilemap> {
    let ppu = preparation.pixels_per_unit.abs().max(f32::EPSILON);
    let tile_world_size = Vec2::new(
        preparation.tileset.tile_size.x as f32 / ppu,
        preparation.tileset.tile_size.y as f32 / ppu,
    );
    let tile_geom: Arc<[[f32; 4]]> =
        build_tile_geom_table(preparation.tileset, tile_world_size).into();
    let range = tilemap_visible_range(
        preparation.tilemap,
        preparation.world_origin,
        tile_world_size,
        viewport,
        tile_geom.as_ref(),
    );
    let tile_uvs: Arc<[[f32; 4]]> =
        build_tile_uv_table(preparation.tileset, preparation.atlas).into();
    prepare_tilemap_with_prepared_tables(
        preparation,
        TilemapPreparedTables {
            range,
            tile_geom,
            tile_uvs,
        },
    )
}

fn prepare_tilemap_with_prepared_tables(
    preparation: TilemapPreparation<'_>,
    tables: TilemapPreparedTables,
) -> Option<CollectedTilemap> {
    let TilemapPreparation {
        tilemap,
        tileset,
        atlas,
        atlas_index,
        world_origin,
        pixels_per_unit,
        tilemap_revision,
    } = preparation;
    let TilemapPreparedTables {
        range,
        tile_geom,
        tile_uvs,
    } = tables;
    if tilemap.is_empty() {
        return None;
    }
    let ppu = pixels_per_unit.abs().max(f32::EPSILON);
    let tile_world_size = Vec2::new(
        tileset.tile_size.x as f32 / ppu,
        tileset.tile_size.y as f32 / ppu,
    );
    if range.is_empty() {
        return None;
    }

    let (tile_buffer, cell_coords) = match tilemap.projection() {
        Projection::Orthogonal => (pack_visible_tiles(tilemap, range), vec![[0u32; 2]]),
        Projection::Isometric => pack_visible_tiles_iso(tilemap, range),
    };
    if tile_buffer.is_empty() {
        return None;
    }
    let tile_uv_count = tileset.tiles.len() as u32;

    let info = TilemapInfo {
        origin: cell_bounds_origin(tilemap, world_origin, tile_world_size).into(),
        tile_world_size: tile_world_size.into(),
        range_origin: [range.min_x, range.min_y],
        range_size: [range.width(), range.height()],
        atlas_size_px: [atlas.width.max(1) as f32, atlas.height.max(1) as f32],
        tile_uv_count,
        projection_kind: tilemap.projection() as u32,
    };
    let upload_keys = tilemap_upload_keys(
        &info,
        tilemap_revision,
        tilemap.tileset().id(),
        tileset.atlas.id(),
        tileset.tiles.len() as u32,
    );

    Some(CollectedTilemap {
        sort_key: encode_tilemap_sort_key(tilemap.sort_layer, tilemap.sort_order, atlas_index),
        info,
        tile_buffer: tile_buffer.into(),
        cell_coords: cell_coords.into(),
        tile_uvs,
        tile_geom,
        upload_keys,
        atlas_asset: tileset.atlas.id(),
        atlas_texture: atlas.gpu_texture,
        atlas_index,
        tileset: tilemap.tileset().clone(),
    })
}

fn tilemap_upload_keys(
    info: &TilemapInfo,
    tilemap_revision: u64,
    tileset: AssetId,
    atlas: AssetId,
    tile_count: u32,
) -> TilemapUploadKeys {
    TilemapUploadKeys::from_info(info, tilemap_revision, tileset, atlas, tile_count)
}

/// Build the per-tile UV lookup table by normalising each
/// [`TileDef::sprite_rect`] against the atlas pixel dimensions. The result
/// is indexed by tile id (entry `i` corresponds to `tileset.tiles[i]`).
///
/// Returns a single zero-filled entry when the tileset has no tile defs —
/// wgpu storage buffers cannot be zero-sized, and any cell carrying a
/// tile id at this point would render as empty regardless (`tile_uv_count
/// == 0` short-circuits the shader's lookup).
pub fn build_tile_uv_table(tileset: &Tileset, atlas: &TextureAtlas) -> Vec<[f32; 4]> {
    let inv_w = 1.0 / atlas.width.max(1) as f32;
    let inv_h = 1.0 / atlas.height.max(1) as f32;
    if tileset.tiles.is_empty() {
        return vec![[0.0; 4]];
    }
    tileset
        .tiles
        .iter()
        .map(|t| {
            // Emit the tile's exact rect in normalised atlas coordinates. The
            // shader clamps the interpolated UV inside this rect (with a
            // half-texel inset) on the fragment side, so a Nearest sampler
            // never rounds across into a neighbouring atlas tile -- mirrors the
            // sprite renderer. Insetting here as well would double-shrink the
            // sampled range and drop a column/row of edge texels.
            [
                t.sprite_rect.min.x * inv_w,
                t.sprite_rect.min.y * inv_h,
                t.sprite_rect.max.x * inv_w,
                t.sprite_rect.max.y * inv_h,
            ]
        })
        .collect()
}

/// Build the per-tile quad-geometry table (see
/// [`CollectedTilemap::tile_geom`] for the entry layout and the placement
/// formula). Indexed by tile id in lockstep with [`build_tile_uv_table`];
/// pads to a single zero entry for tile-def-less tilesets for the same
/// reason (storage buffers cannot be zero-sized; `tile_uv_count == 0`
/// short-circuits the lookup anyway).
///
/// A tile whose `TileDef::anchor` is `None` anchors at the sprite rect's
/// centre, which for a cell-sized rect reproduces uniform cell rendering.
pub fn build_tile_geom_table(tileset: &Tileset, tile_world_size: Vec2) -> Vec<[f32; 4]> {
    if tileset.tiles.is_empty() {
        return vec![[0.0; 4]];
    }
    // World units per source-image pixel, derived from how the cell's pixel
    // size maps onto its world size so oversized rects scale consistently
    // with their grid.
    let scale = tile_world_size
        / Vec2::new(
            tileset.tile_size.x.max(1) as f32,
            tileset.tile_size.y.max(1) as f32,
        );
    tileset
        .tiles
        .iter()
        .map(|t| {
            let size_px = t.sprite_rect.max - t.sprite_rect.min;
            let world_size = size_px * scale;
            let anchor_off = t.anchor.unwrap_or(size_px * 0.5) * scale;
            [anchor_off.x, anchor_off.y, world_size.x, world_size.y]
        })
        .collect()
}

/// Worst-case distance any tile's quad extends beyond its cell's bounding
/// box, per world axis. Derived from the geometry table: relative to the
/// cell centre a quad reaches `anchor_off.x` left, `world_w - anchor_off.x`
/// right, `anchor_off.y` up, and `world_h - anchor_off.y` down, while the
/// cell's own box reaches `tile_world_size / 2` in every direction. Used to
/// inflate the cull viewport so overhanging quads aren't range-culled.
fn max_tile_overhang(tile_geom: &[[f32; 4]], tile_world_size: Vec2) -> Vec2 {
    let half = tile_world_size * 0.5;
    let mut overhang = Vec2::ZERO;
    for &[ax, ay, w, h] in tile_geom {
        overhang.x = overhang.x.max(ax - half.x).max(w - ax - half.x);
        overhang.y = overhang.y.max(ay - half.y).max(h - ay - half.y);
    }
    overhang.max(Vec2::ZERO)
}

fn tilemap_visible_range(
    tilemap: &Tilemap2D,
    world_origin: Vec2,
    tile_world_size: Vec2,
    viewport: Rect2,
    tile_geom: &[[f32; 4]],
) -> TileRange {
    let overhang = max_tile_overhang(tile_geom, tile_world_size);
    tilemap_visible_range_with_overhang(tilemap, world_origin, tile_world_size, viewport, overhang)
}

fn tilemap_visible_range_with_overhang(
    tilemap: &Tilemap2D,
    world_origin: Vec2,
    tile_world_size: Vec2,
    viewport: Rect2,
    overhang: Vec2,
) -> TileRange {
    // Oversized/anchored tiles draw beyond their cell's bounding box, so a
    // cell can be off-screen while its quad is visible. Inflate the cull
    // viewport by the tileset's worst-case overhang before deriving the
    // stable tile range used by both packing and cache identity.
    let cull_viewport = Rect2::new(viewport.min - overhang, viewport.max + overhang);
    let origin = cell_bounds_origin(tilemap, world_origin, tile_world_size);
    let grid_size = tilemap.cell_bounds().size().as_uvec2();
    match tilemap.projection() {
        Projection::Orthogonal => {
            visible_tile_range(origin, tile_world_size, grid_size, cull_viewport)
        }
        Projection::Isometric => {
            visible_tile_range_iso(origin, tile_world_size, grid_size, cull_viewport)
        }
    }
}

/// World position of local cell index `(0, 0)`: the min cell of the
/// tilemap's bounds. The render path indexes the dense cells from that
/// min cell, so it shifts the transform origin by the min cell's offset
/// from cell `(0, 0)`.
fn cell_bounds_origin(tilemap: &Tilemap2D, world_origin: Vec2, tile_world_size: Vec2) -> Vec2 {
    world_origin
        + tilemap
            .projection()
            .cell_offset_local(tilemap.cell_bounds().min(), tile_world_size)
}

mod animation;
mod system;

pub(crate) use system::prepare_tilemap_frame;
pub use system::{
    TilemapFramePrepCache, TilemapFramePrepScratch, TilemapPreparedFrame,
    prepare_tilemap_frame_system,
};
#[cfg(test)]
use system::{tilemap_geometry_table_key, tilemap_lookup_table_key, tilemap_prepared_cache_key};

/// Slice the tilemap's row-major `tiles` array along the half-open `range`
/// of local cell indices (counted from the bounds' min cell), producing a
/// flat cell buffer ordered row-major over the range itself.
/// Empty cells encode with an unset occupied flag.
fn pack_visible_tiles(tilemap: &Tilemap2D, range: TileRange) -> Vec<[u32; 2]> {
    let capacity = range.cell_count();
    let mut out = Vec::with_capacity(capacity);
    let stride = tilemap.cell_bounds().size().x as usize;
    for ty in range.min_y..range.max_y {
        let row_base = ty as usize * stride;
        for tx in range.min_x..range.max_x {
            let cell = tilemap
                .tiles()
                .get(row_base + tx as usize)
                .copied()
                .unwrap_or(TileCell::EMPTY);
            out.push(cell.gpu_words());
        }
    }
    out
}

/// Iso-mode packing. Walks the visible-range bbox, drops empty cells (no
/// quad emitted at all — iso cells overlap, so degenerate quads at the
/// origin would still consume sort slots), and sorts the remaining cells
/// back-to-front by `(grid_x + grid_y)` ascending so painter's blending
/// produces correct overlap. Ties broken by `grid_y` ascending then
/// `grid_x` ascending for a stable order across frames.
///
/// Returns paired `(tile_ids, cell_coords)` so the GPU has both the tile
/// id and the cell's grid coordinates per quad. Lengths always match.
fn pack_visible_tiles_iso(tilemap: &Tilemap2D, range: TileRange) -> (Vec<[u32; 2]>, Vec<[u32; 2]>) {
    let stride = tilemap.cell_bounds().size().x as usize;
    let mut entries: Vec<(u32, u32, TileCell)> = Vec::new();
    for ty in range.min_y..range.max_y {
        let row_base = ty as usize * stride;
        for tx in range.min_x..range.max_x {
            let cell = tilemap
                .tiles()
                .get(row_base + tx as usize)
                .copied()
                .unwrap_or(TileCell::EMPTY);
            if cell.is_empty() {
                continue;
            }
            entries.push((tx, ty, cell));
        }
    }
    // Back-to-front order: lower (gx + gy) sums first, then gy, then gx.
    entries.sort_unstable_by(|a, b| {
        let depth_a = a.0 + a.1;
        let depth_b = b.0 + b.1;
        depth_a
            .cmp(&depth_b)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.0.cmp(&b.0))
    });
    let mut tile_buffer = Vec::with_capacity(entries.len());
    let mut cell_coords = Vec::with_capacity(entries.len());
    for (gx, gy, cell) in entries {
        tile_buffer.push(cell.gpu_words());
        cell_coords.push([gx, gy]);
    }
    (tile_buffer, cell_coords)
}

#[cfg(test)]
#[path = "tests/frame_prep/mod.rs"]
mod tests;
