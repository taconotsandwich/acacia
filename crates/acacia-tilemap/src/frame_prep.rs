//! CPU-side per-frame preparation for the tilemap render path.
//!
//! Two layers:
//! - [`prepare_tilemap`] — pure function, one tilemap layer at a time:
//!   visible-range cull, pack visible-cell slice into a flat `u32` storage
//!   buffer (row-major over the half-open `[min_x..max_x, min_y..max_y]`
//!   rectangle), build the `TilemapInfo` uniform, derive a sort key. No
//!   World access; trivially unit-testable.
//! - [`prepare_tilemap_frame_system`] — `PreRender` system, runs over the
//!   whole World: picks the active `Camera2D`, walks every entity with
//!   `Tilemap + GlobalTransform2D`, drives `prepare_tilemap` for each, and
//!   stores the sorted result in the [`TilemapPreparedFrame`] resource.
//!
//! The downstream GPU work — uniform/storage buffer upload, atlas bind
//! group construction, and `draw` emission — lives in
//! [`crate::render_feature::TilemapRenderFeature`] and consumes the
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
use acacia_render2d::{
    camera2d::{viewport_rect, Camera2D, PixelsPerUnit, ScreenSize},
    Rect2, SpriteAtlasTextures, TextureAtlas,
};
use bytemuck::{Pod, Zeroable};
use glam::Vec2;

use crate::sort::encode_tilemap_sort_key;
use crate::tile_data::EMPTY_TILE;
use crate::tilemap::{Projection, Tilemap};
use crate::tileset::Tileset;
use crate::visible_range::{visible_tile_range, visible_tile_range_iso, TileRange};

/// `u32` sentinel emitted into the visible-tile storage buffer for empty
/// cells. The vertex shader skips quads whose `tile_id == EMPTY_TILE_GPU` by
/// emitting a degenerate triangle.
pub const EMPTY_TILE_GPU: u32 = 0xFFFF_FFFF;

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
}

/// One tilemap ready for upload. The render-feature commit consumes this to
/// build the per-draw bind groups and emit the draw call. Sort with
/// `sort_unstable_by_key(|c| c.sort_key)` alongside `CollectedSprite`s.
#[derive(Debug, Clone)]
pub struct CollectedTilemap {
    pub sort_key: u64,
    pub info: TilemapInfo,
    /// Visible-tile storage buffer payload, one tile id per visible cell in
    /// draw order. For orthogonal layers this is row-major over the
    /// `range_origin..range_size` bbox. For isometric layers cells are
    /// sorted back-to-front (lower `grid_x + grid_y` first) so painter's
    /// blending produces the correct overlap; the parallel
    /// [`cell_coords`](Self::cell_coords) buffer carries the per-cell grid
    /// coordinates the shader needs to position the quad.
    pub tile_buffer: Arc<[u32]>,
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
    /// `centre + (corner - 0.5) * tile_world_size` quad.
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
    prepare_tilemap_with_revision(
        tilemap,
        tileset,
        atlas,
        atlas_index,
        world_origin,
        pixels_per_unit,
        viewport,
        0,
    )
}

fn prepare_tilemap_with_revision(
    tilemap: &Tilemap,
    tileset: &Tileset,
    atlas: &TextureAtlas,
    atlas_index: u32,
    world_origin: Vec2,
    pixels_per_unit: f32,
    viewport: Rect2,
    tilemap_revision: u64,
) -> Option<CollectedTilemap> {
    let ppu = pixels_per_unit.abs().max(f32::EPSILON);
    let tile_world_size = Vec2::new(
        tileset.tile_size.x as f32 / ppu,
        tileset.tile_size.y as f32 / ppu,
    );
    let tile_geom: Arc<[[f32; 4]]> = build_tile_geom_table(tileset, tile_world_size).into();
    let range = tilemap_visible_range(
        tilemap,
        world_origin,
        tile_world_size,
        viewport,
        tile_geom.as_ref(),
    );
    prepare_tilemap_with_prepared_tables(
        tilemap,
        tileset,
        atlas,
        atlas_index,
        world_origin,
        pixels_per_unit,
        range,
        tilemap_revision,
        tile_geom,
        build_tile_uv_table(tileset, atlas).into(),
    )
}

#[allow(clippy::too_many_arguments)]
fn prepare_tilemap_with_prepared_tables(
    tilemap: &Tilemap,
    tileset: &Tileset,
    atlas: &TextureAtlas,
    atlas_index: u32,
    world_origin: Vec2,
    pixels_per_unit: f32,
    range: TileRange,
    tilemap_revision: u64,
    tile_geom: Arc<[[f32; 4]]>,
    tile_uvs: Arc<[[f32; 4]]>,
) -> Option<CollectedTilemap> {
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
        origin: world_origin.into(),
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
    tilemap: &Tilemap,
    world_origin: Vec2,
    tile_world_size: Vec2,
    viewport: Rect2,
    tile_geom: &[[f32; 4]],
) -> TileRange {
    let overhang = max_tile_overhang(tile_geom, tile_world_size);
    tilemap_visible_range_with_overhang(tilemap, world_origin, tile_world_size, viewport, overhang)
}

fn tilemap_visible_range_with_overhang(
    tilemap: &Tilemap,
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
    match tilemap.projection() {
        Projection::Orthogonal => {
            visible_tile_range(world_origin, tile_world_size, tilemap.size(), cull_viewport)
        }
        Projection::Isometric => {
            visible_tile_range_iso(world_origin, tile_world_size, tilemap.size(), cull_viewport)
        }
    }
}

/// Per-frame collected output: every visible tilemap layer ready to draw,
/// sorted ascending by `sort_key` so the consuming render feature can walk
/// the slice in painter's order without re-sorting. Stored as a `Resource`
/// in the World; rebuilt every frame by [`prepare_tilemap_frame_system`].
#[derive(Debug, Clone, Default)]
pub struct TilemapPreparedFrame {
    pub tilemaps: Vec<CollectedTilemap>,
}

impl Resource for TilemapPreparedFrame {}

impl TilemapPreparedFrame {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.tilemaps.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.tilemaps.is_empty()
    }

    pub fn len(&self) -> usize {
        self.tilemaps.len()
    }
}

#[derive(Debug, Default)]
pub struct TilemapFramePrepCache {
    tile_uvs: HashMap<TilemapLookupTableKey, Arc<[[f32; 4]]>>,
    tile_geom: HashMap<TilemapGeometryTableKey, Arc<[[f32; 4]]>>,
    tile_overhang: HashMap<TilemapGeometryTableKey, Vec2>,
    prepared: HashMap<TilemapPreparedCacheKey, CollectedTilemap>,
}

impl Resource for TilemapFramePrepCache {}

impl TilemapFramePrepCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.tile_uvs.clear();
        self.tile_geom.clear();
        self.tile_overhang.clear();
        self.prepared.clear();
    }

    fn tile_uvs(
        &mut self,
        key: TilemapLookupTableKey,
        tileset: &Tileset,
        atlas: &TextureAtlas,
    ) -> Arc<[[f32; 4]]> {
        self.tile_uvs
            .entry(key)
            .or_insert_with(|| build_tile_uv_table(tileset, atlas).into())
            .clone()
    }

    fn tile_geom(
        &mut self,
        key: TilemapGeometryTableKey,
        tileset: &Tileset,
        tile_world_size: Vec2,
    ) -> Arc<[[f32; 4]]> {
        self.tile_geom
            .entry(key)
            .or_insert_with(|| build_tile_geom_table(tileset, tile_world_size).into())
            .clone()
    }

    fn tile_overhang(
        &mut self,
        key: TilemapGeometryTableKey,
        tile_geom: &[[f32; 4]],
        tile_world_size: Vec2,
    ) -> Vec2 {
        *self
            .tile_overhang
            .entry(key)
            .or_insert_with(|| max_tile_overhang(tile_geom, tile_world_size))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct TilemapPreparedCacheKey {
    entity: acacia_core::Entity,
    tilemap_revision: u64,
    tilemap_size: [u32; 2],
    projection_kind: u32,
    world_origin: [u32; 2],
    range_origin: [u32; 2],
    range_size: [u32; 2],
    sort_layer: u8,
    sort_order: i16,
    atlas_index: u32,
    atlas_asset: AssetId,
    atlas_texture: Option<TextureHandle>,
    tile_uvs: TilemapLookupTableKey,
    tile_geom: TilemapGeometryTableKey,
}

#[allow(clippy::too_many_arguments)]
fn tilemap_prepared_cache_key(
    entity: acacia_core::Entity,
    tilemap: &Tilemap,
    world_origin: Vec2,
    range: TileRange,
    atlas_index: u32,
    atlas_asset: AssetId,
    atlas_texture: Option<TextureHandle>,
    tile_uvs: TilemapLookupTableKey,
    tile_geom: TilemapGeometryTableKey,
) -> TilemapPreparedCacheKey {
    TilemapPreparedCacheKey {
        entity,
        tilemap_revision: tilemap.revision(),
        tilemap_size: [tilemap.size().x, tilemap.size().y],
        projection_kind: tilemap.projection() as u32,
        world_origin: [world_origin.x.to_bits(), world_origin.y.to_bits()],
        range_origin: [range.min_x, range.min_y],
        range_size: [range.width(), range.height()],
        sort_layer: tilemap.sort_layer,
        sort_order: tilemap.sort_order,
        atlas_index,
        atlas_asset,
        atlas_texture,
        tile_uvs,
        tile_geom,
    }
}

fn tilemap_lookup_table_key(
    tileset_asset: AssetId,
    tileset: &Tileset,
    atlas: &TextureAtlas,
) -> TilemapLookupTableKey {
    TilemapLookupTableKey {
        tileset: tileset_asset,
        atlas: tileset.atlas.id(),
        atlas_size_px: [
            (atlas.width.max(1) as f32).to_bits(),
            (atlas.height.max(1) as f32).to_bits(),
        ],
        tile_count: tileset.tiles.len() as u32,
    }
}

fn tilemap_geometry_table_key(
    tileset_asset: AssetId,
    tileset: &Tileset,
    tile_world_size: Vec2,
) -> TilemapGeometryTableKey {
    TilemapGeometryTableKey {
        tileset: tileset_asset,
        tile_world_size: [tile_world_size.x.to_bits(), tile_world_size.y.to_bits()],
        tile_count: tileset.tiles.len() as u32,
    }
}

#[derive(Debug, Default)]
pub struct TilemapFramePrepScratch {
    candidates: Vec<(acacia_core::Entity, Vec2)>,
    atlas_ids: Vec<AssetId>,
    prepared: Vec<CollectedTilemap>,
    live_prepared_keys: HashSet<TilemapPreparedCacheKey>,
}

impl Resource for TilemapFramePrepScratch {}

impl TilemapFramePrepScratch {
    pub fn new() -> Self {
        Self::default()
    }
}

/// `PreRender` system. Walks every entity with `Tilemap + GlobalTransform2D`,
/// resolves the referenced `Tileset` + `TextureAtlas` through their loaded
/// handles, computes the per-tilemap visible range and packed tile buffer,
/// assigns a per-frame dense atlas index, and stores a sorted list of
/// [`CollectedTilemap`]s in the [`TilemapPreparedFrame`] resource for the
/// render feature to consume.
///
/// Entities are skipped when:
/// - The active `Camera2D` is missing.
/// - The tileset asset isn't loaded yet (placeholder handle / pending load).
/// - The atlas asset isn't loaded yet.
/// - The tilemap is degenerate (`size = (0, 0)`) or doesn't intersect the
///   viewport.
///
/// The atlas-index assignment matches `acacia-render2d::collect_sprites`:
/// atlases are sorted by their stable `AssetId` so identical scenes produce
/// identical sort keys across runs.
pub fn prepare_tilemap_frame_system(world: &mut World) {
    let camera_tid = TypedComponentTypeId::<Camera2D>::of();
    let transform_tid = TypedComponentTypeId::<GlobalTransform2D>::of();
    let tilemap_tid = TypedComponentTypeId::<Tilemap>::of();

    let viewport = match active_viewport(world, camera_tid, transform_tid) {
        Some(rect) => rect,
        None => {
            if let Some(frame) = world.get_resource_mut::<TilemapPreparedFrame>() {
                frame.clear();
            }
            return;
        }
    };
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .copied()
        .unwrap_or_default()
        .0;

    // Collect every (entity, world_origin) candidate first, so we can release
    // archetype borrows before we look up assets and mutate the prepared
    // frame.
    let mut scratch = world
        .remove_resource::<TilemapFramePrepScratch>()
        .unwrap_or_default();
    scratch.candidates.clear();
    scratch.atlas_ids.clear();
    scratch.prepared.clear();
    scratch.live_prepared_keys.clear();

    for table in world.archetypes().tables_iter() {
        if !table.has_component(tilemap_tid.raw()) || !table.has_component(transform_tid.raw()) {
            continue;
        }
        for entity in table.entities() {
            let Some(transform) = world.get_component_with_id(*entity, transform_tid) else {
                continue;
            };
            scratch.candidates.push((*entity, transform.position));
        }
    }
    // Tileset asset references the atlas through `Handle<TextureAtlas>` fields
    // populated by `TilesetLoader` using `Handle::<TextureAtlas>::new(id)` —
    // these are *independent* HandleInner objects, not the server's tracked
    // handles. To observe atlas load completion we resolve through the
    // server's canonical handle table (mirrors
    // `acacia_render2d::atlas_upload::upload_sprite_atlas_textures_system`).

    // First pass: gather distinct loaded atlases by AssetId so we can assign
    // a deterministic per-frame index. Sort the resulting list by AssetId for
    // stability across runs. Prefer the baked handle on the tileset (test
    // fixtures hand-populate it via `set_loaded`); fall back to the server's
    // canonical handle table for runtime-loaded atlases whose bake-time
    // handle was created bare by `TilesetLoader`.
    for (entity, _) in &scratch.candidates {
        if let Some(atlas_id) = (|| {
            let tilemap = world.get_component_with_id(*entity, tilemap_tid)?;
            let server = world.get_resource::<AssetServer>();
            let tileset_handle = canonical_tileset_handle(server, tilemap.tileset());
            let tileset = tileset_handle.get()?;
            let atlas_id = tileset.atlas.id();
            if atlas_id == AssetId::NIL {
                return None;
            }
            if tileset.atlas.get().is_some() {
                return Some(atlas_id);
            }
            let server = world.get_resource::<AssetServer>()?;
            let canonical = server
                .get_handle::<TextureAtlas>(atlas_id)
                .unwrap_or_else(|| server.load::<TextureAtlas>(atlas_id));
            canonical.get().map(|_| atlas_id)
        })() {
            scratch.atlas_ids.push(atlas_id);
        }
    }
    scratch.atlas_ids.sort_by_key(|id| id.uuid());
    scratch.atlas_ids.dedup();

    let mut prep_cache = world
        .remove_resource::<TilemapFramePrepCache>()
        .unwrap_or_default();
    scratch.prepared.reserve(scratch.candidates.len());
    scratch.live_prepared_keys.reserve(scratch.candidates.len());
    let mut candidates = std::mem::take(&mut scratch.candidates);
    for (entity, world_origin) in candidates.drain(..) {
        let Some(tilemap) = world.get_component_with_id(entity, tilemap_tid) else {
            continue;
        };
        let tileset_asset = tilemap.tileset().id();
        let server = world.get_resource::<AssetServer>();
        let tileset_handle = canonical_tileset_handle(server, tilemap.tileset());
        let Some(tileset) = tileset_handle.get() else {
            continue;
        };
        let atlas_id = tileset.atlas.id();
        // Prefer the baked handle (test fixtures use `set_loaded` directly).
        // Fall back to the server's canonical handle table for runtime-loaded
        // atlases — `TilesetLoader::add_dependency` makes the server load the
        // atlas, but the handle baked into the Tileset asset stays bare and
        // never observes the load completion.
        let atlas_handle = if tileset.atlas.get().is_some() {
            tileset.atlas.clone()
        } else {
            match world.get_resource::<AssetServer>() {
                Some(server) if atlas_id != AssetId::NIL => server
                    .get_handle::<TextureAtlas>(atlas_id)
                    .unwrap_or_else(|| server.load::<TextureAtlas>(atlas_id)),
                _ => tileset.atlas.clone(),
            }
        };
        let Some(atlas) = atlas_handle.get() else {
            continue;
        };
        let atlas_index = match scratch.atlas_ids.iter().position(|id| *id == atlas_id) {
            Some(i) => i as u32,
            None => continue,
        };
        let tile_world_size = Vec2::new(
            tileset.tile_size.x as f32 / ppu.abs().max(f32::EPSILON),
            tileset.tile_size.y as f32 / ppu.abs().max(f32::EPSILON),
        );
        let tile_geom_key = tilemap_geometry_table_key(tileset_asset, &tileset, tile_world_size);
        let tile_uvs_key = tilemap_lookup_table_key(tileset_asset, &tileset, &atlas);
        let tile_geom = prep_cache.tile_geom(tile_geom_key, &tileset, tile_world_size);
        let tile_uvs = prep_cache.tile_uvs(tile_uvs_key, &tileset, &atlas);
        let overhang = prep_cache.tile_overhang(tile_geom_key, tile_geom.as_ref(), tile_world_size);
        let range = tilemap_visible_range_with_overhang(
            tilemap,
            world_origin,
            tile_world_size,
            viewport,
            overhang,
        );
        if range.is_empty() {
            continue;
        }
        let atlas_texture = atlas.gpu_texture.or_else(|| {
            world
                .get_resource::<SpriteAtlasTextures>()
                .and_then(|cache| cache.get(atlas_id))
        });
        let prepared_key = tilemap_prepared_cache_key(
            entity,
            tilemap,
            world_origin,
            range,
            atlas_index,
            tileset.atlas.id(),
            atlas_texture,
            tile_uvs_key,
            tile_geom_key,
        );
        if let Some(cached) = prep_cache.prepared.get(&prepared_key) {
            scratch.live_prepared_keys.insert(prepared_key);
            scratch.prepared.push(cached.clone());
            continue;
        }
        if let Some(mut collected) = prepare_tilemap_with_prepared_tables(
            tilemap,
            &tileset,
            &atlas,
            atlas_index,
            world_origin,
            ppu,
            range,
            tilemap.revision(),
            tile_geom,
            tile_uvs,
        ) {
            // The atlas asset's `gpu_texture` field is None for runtime-loaded
            // atlases; the actual handle lives in the shared
            // `SpriteAtlasTextures` side-table written by
            // `upload_tilemap_atlas_textures_system` (mirrors the sprite path's
            // `acacia_render2d::render_feature::collect_sprites` fallback).
            collected.atlas_texture = atlas_texture;
            scratch.live_prepared_keys.insert(prepared_key);
            prep_cache.prepared.insert(prepared_key, collected.clone());
            scratch.prepared.push(collected);
        }
    }
    candidates.clear();
    scratch.candidates = candidates;
    prep_cache
        .prepared
        .retain(|key, _| scratch.live_prepared_keys.contains(key));
    world.insert_resource(prep_cache);

    scratch.prepared.sort_unstable_by_key(|c| c.sort_key);

    let frame = match world.get_resource_mut::<TilemapPreparedFrame>() {
        Some(existing) => existing,
        None => {
            world.insert_resource(TilemapPreparedFrame::new());
            world.resource_mut::<TilemapPreparedFrame>()
        }
    };
    frame.clear();
    frame.tilemaps.extend(scratch.prepared.drain(..));
    world.insert_resource(scratch);
}

/// Pick the active `Camera2D` (highest priority; first-iterated wins on tie)
/// and return its world-space viewport. Returns `None` when no camera is
/// present or its transform is missing.
///
/// Tiebreak matches `acacia-render2d::render_feature::collect_sprites` (strict
/// `>` comparison, so the first iterated camera at a given priority wins).
/// Cross-feature consistency: a scene with two equal-priority `Camera2D`s
/// must yield the same active camera for sprite culling, sprite view
/// uniform, and tilemap prep — otherwise sprites and tilemaps in the same
/// frame would cull against different viewports.
fn active_viewport(
    world: &World,
    camera_tid: TypedComponentTypeId<Camera2D>,
    transform_tid: TypedComponentTypeId<GlobalTransform2D>,
) -> Option<Rect2> {
    let screen = world
        .get_resource::<ScreenSize>()
        .copied()
        .unwrap_or_default();
    let ppu = world
        .get_resource::<PixelsPerUnit>()
        .copied()
        .unwrap_or_default();

    let mut best: Option<(Camera2D, Vec2)> = None;
    for table in world.archetypes().tables_iter() {
        if !table.has_component(camera_tid.raw()) || !table.has_component(transform_tid.raw()) {
            continue;
        }
        for entity in table.entities() {
            let Some(cam) = world.get_component_with_id(*entity, camera_tid).copied() else {
                continue;
            };
            if !cam.enabled {
                continue;
            }
            let Some(transform) = world.get_component_with_id(*entity, transform_tid) else {
                continue;
            };
            if best
                .as_ref()
                .map(|(c, _)| cam.priority > c.priority)
                .unwrap_or(true)
            {
                best = Some((cam, transform.position));
            }
        }
    }

    let (cam, pos) = best?;
    Some(viewport_rect(&cam, pos, &screen, &ppu))
}

/// Resolve a tilemap's tileset handle to the one that actually carries data.
pub fn canonical_tileset_handle(
    server: Option<&AssetServer>,
    handle: &Handle<Tileset>,
) -> Handle<Tileset> {
    // A handle that already carries loaded data (baked into a node file, or set
    // up directly in tests) is authoritative — use it as-is. Only a bare runtime
    // handle, whose payload lives in the server's canonical table, needs to be
    // resolved through the AssetServer. Mirrors the atlas resolver above.
    if handle.get().is_some() {
        return handle.clone();
    }
    match server {
        Some(server) => server
            .get_handle::<Tileset>(handle.id())
            .unwrap_or_else(|| server.load::<Tileset>(handle.id())),
        None => handle.clone(),
    }
}

/// Slice the tilemap's row-major `tiles` array along the half-open `range`,
/// producing a flat `Vec<u32>` ordered row-major over the range itself.
/// `None` cells encode to [`EMPTY_TILE_GPU`].
fn pack_visible_tiles(tilemap: &Tilemap, range: TileRange) -> Vec<u32> {
    let capacity = range.cell_count();
    let mut out = Vec::with_capacity(capacity);
    let stride = tilemap.size().x as usize;
    for ty in range.min_y..range.max_y {
        let row_base = ty as usize * stride;
        for tx in range.min_x..range.max_x {
            let cell = tilemap
                .tiles()
                .get(row_base + tx as usize)
                .copied()
                .flatten();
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

/// Iso-mode packing. Walks the visible-range bbox, drops `None` cells (no
/// quad emitted at all — iso cells overlap, so degenerate quads at the
/// origin would still consume sort slots), and sorts the remaining cells
/// back-to-front by `(grid_x + grid_y)` ascending so painter's blending
/// produces correct overlap. Ties broken by `grid_y` ascending then
/// `grid_x` ascending for a stable order across frames.
///
/// Returns paired `(tile_ids, cell_coords)` so the GPU has both the tile
/// id and the cell's grid coordinates per quad. Lengths always match.
fn pack_visible_tiles_iso(tilemap: &Tilemap, range: TileRange) -> (Vec<u32>, Vec<[u32; 2]>) {
    let stride = tilemap.size().x as usize;
    let mut entries: Vec<(u32, u32, u32)> = Vec::new();
    for ty in range.min_y..range.max_y {
        let row_base = ty as usize * stride;
        for tx in range.min_x..range.max_x {
            let cell = tilemap
                .tiles()
                .get(row_base + tx as usize)
                .copied()
                .flatten();
            let raw = match cell {
                None => continue,
                Some(id) if id == EMPTY_TILE => continue,
                Some(id) => id as u32,
            };
            entries.push((tx, ty, raw));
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
    for (gx, gy, id) in entries {
        tile_buffer.push(id);
        cell_coords.push([gx, gy]);
    }
    (tile_buffer, cell_coords)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_loader::loader::{AssetLoader, LoadContext};
    use glam::UVec2;

    fn make_tileset(tile_size: UVec2) -> Tileset {
        Tileset {
            atlas: Handle::<TextureAtlas>::new(AssetId::new()),
            tile_size,
            tiles: Vec::new(),
        }
    }

    struct TestTilesetLoader;

    impl AssetLoader for TestTilesetLoader {
        type Asset = Tileset;

        fn load(
            &self,
            _bytes: &[u8],
            _ctx: &mut LoadContext,
        ) -> Result<Tileset, acacia_loader::AssetError> {
            Ok(make_tileset(UVec2::new(16, 16)))
        }

        fn extensions(&self) -> &[&str] {
            &["test-tileset"]
        }
    }

    #[test]
    fn canonical_tileset_handle_resolves_bare_handle_from_asset_server() {
        let id = AssetId::new();
        let mut server = AssetServer::new();
        server.register_loader(TestTilesetLoader);
        let loaded = server.load_from_bytes::<Tileset>(id, b"tileset");
        assert!(loaded.get().is_some());

        let bare = Handle::<Tileset>::new(id);
        assert!(bare.get().is_none());

        let resolved = canonical_tileset_handle(Some(&server), &bare);
        assert_eq!(resolved.id(), id);
        assert!(resolved.get().is_some());
    }

    #[test]
    fn active_viewport_ignores_disabled_high_priority_camera() {
        let mut world = World::new();
        world.register_component::<Camera2D>("Camera2D");
        world.register_component::<GlobalTransform2D>("GlobalTransform2D");
        world.insert_resource(ScreenSize {
            width: 200,
            height: 100,
        });
        world.insert_resource(PixelsPerUnit(10.0));

        let disabled = world.spawn();
        world.add_component(
            disabled,
            Camera2D {
                enabled: false,
                priority: 100,
                ..Default::default()
            },
        );
        world.add_component(
            disabled,
            GlobalTransform2D {
                position: Vec2::new(50.0, 50.0),
                ..Default::default()
            },
        );

        let enabled = world.spawn();
        world.add_component(
            enabled,
            Camera2D {
                enabled: true,
                priority: 1,
                ..Default::default()
            },
        );
        world.add_component(
            enabled,
            GlobalTransform2D {
                position: Vec2::new(2.0, 3.0),
                ..Default::default()
            },
        );

        let rect = active_viewport(
            &world,
            TypedComponentTypeId::<Camera2D>::of(),
            TypedComponentTypeId::<GlobalTransform2D>::of(),
        )
        .expect("enabled camera should produce a viewport");
        assert_eq!(rect.center(), Vec2::new(2.0, 3.0));
    }

    fn make_atlas(width: u32, height: u32) -> TextureAtlas {
        TextureAtlas {
            width,
            height,
            ..Default::default()
        }
    }

    #[test]
    fn frame_prep_cache_reuses_tileset_lookup_tables() {
        use crate::tileset::TileDef;

        let tileset_asset = AssetId::new();
        let atlas = make_atlas(64, 64);
        let tileset = Tileset {
            atlas: Handle::<TextureAtlas>::new(AssetId::new()),
            tile_size: UVec2::new(16, 16),
            tiles: vec![TileDef::from_rect(Rect2::new(
                Vec2::ZERO,
                Vec2::new(16.0, 16.0),
            ))],
        };
        let mut cache = TilemapFramePrepCache::new();
        let tile_world_size = Vec2::new(1.0, 1.0);
        let uv_key = tilemap_lookup_table_key(tileset_asset, &tileset, &atlas);
        let geom_key = tilemap_geometry_table_key(tileset_asset, &tileset, tile_world_size);

        let first_uvs = cache.tile_uvs(uv_key, &tileset, &atlas);
        let first_geom = cache.tile_geom(geom_key, &tileset, tile_world_size);
        let first_overhang = cache.tile_overhang(geom_key, first_geom.as_ref(), tile_world_size);
        let second_uvs = cache.tile_uvs(uv_key, &tileset, &atlas);
        let second_geom = cache.tile_geom(geom_key, &tileset, tile_world_size);
        let second_overhang = cache.tile_overhang(geom_key, second_geom.as_ref(), tile_world_size);

        assert_eq!(first_uvs, second_uvs);
        assert_eq!(first_geom, second_geom);
        assert_eq!(first_overhang, second_overhang);
        assert_eq!(cache.tile_uvs.len(), 1);
        assert_eq!(cache.tile_geom.len(), 1);
        assert_eq!(cache.tile_overhang.len(), 1);
    }

    #[test]
    fn prepared_cache_key_ignores_subtile_viewport_jitter() {
        let entity = acacia_core::Entity::new(7, 1);
        let tileset_asset = AssetId::new();
        let atlas_asset = AssetId::new();
        let atlas_texture = Some(TextureHandle::PLACEHOLDER);
        let tilemap = make_tilemap(UVec2::new(16, 16), vec![Some(1); 16 * 16], 0, 0);
        let tileset = make_tileset(UVec2::new(16, 16));
        let tile_world_size = Vec2::new(1.0, 1.0);
        let tile_geom = build_tile_geom_table(&tileset, tile_world_size);
        let first_viewport = Rect2::new(Vec2::new(0.05, 0.05), Vec2::new(7.05, 7.05));
        let second_viewport = Rect2::new(Vec2::new(0.25, 0.25), Vec2::new(7.25, 7.25));
        let first_range = tilemap_visible_range(
            &tilemap,
            Vec2::ZERO,
            tile_world_size,
            first_viewport,
            &tile_geom,
        );
        let second_range = tilemap_visible_range(
            &tilemap,
            Vec2::ZERO,
            tile_world_size,
            second_viewport,
            &tile_geom,
        );

        assert_eq!(first_range, second_range);

        let first_key = tilemap_prepared_cache_key(
            entity,
            &tilemap,
            Vec2::ZERO,
            first_range,
            0,
            atlas_asset,
            atlas_texture,
            TilemapLookupTableKey {
                tileset: tileset_asset,
                atlas: atlas_asset,
                atlas_size_px: [64.0f32.to_bits(), 64.0f32.to_bits()],
                tile_count: tileset.tiles.len() as u32,
            },
            TilemapGeometryTableKey {
                tileset: tileset_asset,
                tile_world_size: [1.0f32.to_bits(), 1.0f32.to_bits()],
                tile_count: tileset.tiles.len() as u32,
            },
        );
        let second_key = tilemap_prepared_cache_key(
            entity,
            &tilemap,
            Vec2::ZERO,
            second_range,
            0,
            atlas_asset,
            atlas_texture,
            TilemapLookupTableKey {
                tileset: tileset_asset,
                atlas: atlas_asset,
                atlas_size_px: [64.0f32.to_bits(), 64.0f32.to_bits()],
                tile_count: tileset.tiles.len() as u32,
            },
            TilemapGeometryTableKey {
                tileset: tileset_asset,
                tile_world_size: [1.0f32.to_bits(), 1.0f32.to_bits()],
                tile_count: tileset.tiles.len() as u32,
            },
        );

        assert_eq!(first_key, second_key);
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
        assert_eq!(result.tile_buffer.as_ref(), &[0, 1, 2, 3, 4, 5]);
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
            result.tile_buffer.as_ref(),
            &[0, EMPTY_TILE_GPU, EMPTY_TILE_GPU, 1]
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
        assert_eq!(result.tile_buffer.as_ref(), &[11, 12, 21, 22]);
    }

    #[test]
    fn sort_key_carries_layer_order_atlas() {
        let tilemap = make_tilemap(UVec2::new(1, 1), vec![Some(0)], 4, -2);
        let tileset = make_tileset(UVec2::new(16, 16));
        let atlas = make_atlas(256, 256);
        let viewport = Rect2::new(Vec2::splat(-100.0), Vec2::splat(100.0));
        let result =
            prepare_tilemap(&tilemap, &tileset, &atlas, 9, Vec2::ZERO, 100.0, viewport).unwrap();
        let expected = acacia_render2d::sort_key::encode(4, false, -2, 9, 0);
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
        // No tile defs in the tileset → UV table is a single zero-pad entry
        // (storage buffers can't be empty) and the count reports zero so the
        // shader skips lookups. The geometry table pads identically.
        assert_eq!(result.info.tile_uv_count, 0);
        assert_eq!(result.tile_uvs.as_ref(), &[[0.0; 4]]);
        assert_eq!(result.tile_geom.as_ref(), &[[0.0; 4]]);
    }

    #[test]
    fn build_tile_uv_table_normalises_sprite_rects_to_atlas_dimensions() {
        use crate::tileset::TileDef;
        use acacia_render2d::Rect2;

        // 1024x512 atlas, one tile at rect (100, 50) - (200, 100).
        // Expected normalised UV = [100/1024, 50/512, 200/1024, 100/512].
        let atlas = make_atlas(1024, 512);
        let tileset = Tileset {
            atlas: Handle::<TextureAtlas>::new(AssetId::new()),
            tile_size: UVec2::new(64, 64),
            tiles: vec![TileDef::from_rect(Rect2::new(
                Vec2::new(100.0, 50.0),
                Vec2::new(200.0, 100.0),
            ))],
        };
        let table = build_tile_uv_table(&tileset, &atlas);
        assert_eq!(table.len(), 1);
        let entry = table[0];
        assert!((entry[0] - 100.0 / 1024.0).abs() < 1e-6);
        assert!((entry[1] - 50.0 / 512.0).abs() < 1e-6);
        assert!((entry[2] - 200.0 / 1024.0).abs() < 1e-6);
        assert!((entry[3] - 100.0 / 512.0).abs() < 1e-6);
    }

    #[test]
    fn build_tile_uv_table_returns_single_zero_entry_for_empty_tileset() {
        let atlas = make_atlas(256, 256);
        let tileset = make_tileset(UVec2::new(16, 16));
        assert!(tileset.tiles.is_empty());
        let table = build_tile_uv_table(&tileset, &atlas);
        assert_eq!(
            table,
            vec![[0.0, 0.0, 0.0, 0.0]],
            "storage buffer must not be empty; pad to one entry"
        );
    }

    #[test]
    fn build_tile_uv_table_handles_multiple_tiles() {
        use crate::tileset::TileDef;
        use acacia_render2d::Rect2;

        // 4 tiles in a 32x32 atlas, each 16x16.
        let atlas = make_atlas(32, 32);
        let tileset = Tileset {
            atlas: Handle::<TextureAtlas>::new(AssetId::new()),
            tile_size: UVec2::new(16, 16),
            tiles: vec![
                TileDef::from_rect(Rect2::new(Vec2::ZERO, Vec2::new(16.0, 16.0))),
                TileDef::from_rect(Rect2::new(Vec2::new(16.0, 0.0), Vec2::new(32.0, 16.0))),
                TileDef::from_rect(Rect2::new(Vec2::new(0.0, 16.0), Vec2::new(16.0, 32.0))),
                TileDef::from_rect(Rect2::new(Vec2::new(16.0, 16.0), Vec2::splat(32.0))),
            ],
        };
        let table = build_tile_uv_table(&tileset, &atlas);
        assert_eq!(table.len(), 4);
        assert_eq!(table[0], [0.0, 0.0, 0.5, 0.5]);
        assert_eq!(table[1], [0.5, 0.0, 1.0, 0.5]);
        assert_eq!(table[2], [0.0, 0.5, 0.5, 1.0]);
        assert_eq!(table[3], [0.5, 0.5, 1.0, 1.0]);
    }

    #[test]
    fn build_tile_geom_table_centres_cell_sized_tiles_by_default() {
        use crate::tileset::TileDef;

        // A 16x16 rect on 16x16 cells with tile_world_size (1, 0.5): the
        // quad is exactly one cell, anchored at its centre → offset is half
        // the world size on each axis.
        let tileset = Tileset {
            atlas: Handle::<TextureAtlas>::new(AssetId::new()),
            tile_size: UVec2::new(16, 16),
            tiles: vec![TileDef::from_rect(Rect2::new(
                Vec2::ZERO,
                Vec2::splat(16.0),
            ))],
        };
        let table = build_tile_geom_table(&tileset, Vec2::new(1.0, 0.5));
        assert_eq!(table, vec![[0.5, 0.25, 1.0, 0.5]]);
    }

    #[test]
    fn build_tile_geom_table_scales_oversized_anchored_tiles() {
        use crate::tileset::TileDef;

        // A 32x96 rect on 16x16 cells with tile_world_size (1, 1): pixel
        // scale is 1/16 per axis → world size (2, 6). The authored anchor
        // (16, 80) px lands at world offset (1, 5).
        let mut tall = TileDef::from_rect(Rect2::new(Vec2::ZERO, Vec2::new(32.0, 96.0)));
        tall.anchor = Some(Vec2::new(16.0, 80.0));
        let tileset = Tileset {
            atlas: Handle::<TextureAtlas>::new(AssetId::new()),
            tile_size: UVec2::new(16, 16),
            tiles: vec![tall],
        };
        let table = build_tile_geom_table(&tileset, Vec2::new(1.0, 1.0));
        assert_eq!(table, vec![[1.0, 5.0, 2.0, 6.0]]);
    }

    #[test]
    fn build_tile_geom_table_pads_empty_tileset() {
        let tileset = make_tileset(UVec2::new(16, 16));
        assert!(tileset.tiles.is_empty());
        let table = build_tile_geom_table(&tileset, Vec2::new(1.0, 1.0));
        assert_eq!(
            table,
            vec![[0.0; 4]],
            "storage buffer must not be empty; pad to one entry"
        );
    }

    #[test]
    fn oversized_tile_survives_viewport_cull_above_its_cell() {
        use crate::tileset::TileDef;

        // One 16x48 tile on a 16x16-cell grid at ppu=16 → cell world size 1,
        // quad world size (1, 3). Anchor (8, 40) px → world offset (0.5, 2.5),
        // so the quad rises 2.0 world units above the cell's own box [0, 1].
        let mut tall = TileDef::from_rect(Rect2::new(Vec2::ZERO, Vec2::new(16.0, 48.0)));
        tall.anchor = Some(Vec2::new(8.0, 40.0));
        let tileset = Tileset {
            atlas: Handle::<TextureAtlas>::new(AssetId::new()),
            tile_size: UVec2::new(16, 16),
            tiles: vec![tall],
        };
        let tilemap = make_tilemap(UVec2::new(1, 1), vec![Some(0)], 0, 0);
        let atlas = make_atlas(256, 256);
        // The viewport overlaps only the quad's overhang above the cell.
        let viewport = Rect2::new(Vec2::new(0.0, 2.0), Vec2::new(1.0, 3.0));
        let result = prepare_tilemap(&tilemap, &tileset, &atlas, 0, Vec2::ZERO, 16.0, viewport)
            .expect("overhanging quad must keep its cell in the draw list");
        assert_eq!(result.tile_buffer.as_ref(), &[0]);
        assert_eq!(result.tile_geom.as_ref(), &[[0.5, 2.5, 1.0, 3.0]]);

        // Control: a cell-sized tile with the default anchor has no overhang,
        // so the same viewport culls the tilemap entirely.
        let tileset_flat = Tileset {
            atlas: Handle::<TextureAtlas>::new(AssetId::new()),
            tile_size: UVec2::new(16, 16),
            tiles: vec![TileDef::from_rect(Rect2::new(
                Vec2::ZERO,
                Vec2::splat(16.0),
            ))],
        };
        let result = prepare_tilemap(
            &tilemap,
            &tileset_flat,
            &atlas,
            0,
            Vec2::ZERO,
            16.0,
            viewport,
        );
        assert!(
            result.is_none(),
            "no overhang → off-viewport cell must cull"
        );
    }

    #[test]
    fn anchored_world_pos_formula_mirrors_shader() {
        // CPU mirror of the WGSL placement:
        // world = centre + (corner.x * w - ax, (corner.y - 1) * h + ay).
        let place = |centre: Vec2, geom: [f32; 4], corner: Vec2| -> Vec2 {
            Vec2::new(
                centre.x + corner.x * geom[2] - geom[0],
                centre.y + (corner.y - 1.0) * geom[3] + geom[1],
            )
        };
        let centre = Vec2::new(10.0, 5.0);
        // A default-anchored cell-sized tile (tw=1, th=0.5) reduces to the
        // classic centre ± half-extent quad.
        let geom = [0.5, 0.25, 1.0, 0.5];
        assert_eq!(
            place(centre, geom, Vec2::new(0.0, 0.0)),
            Vec2::new(9.5, 4.75)
        );
        assert_eq!(
            place(centre, geom, Vec2::new(1.0, 1.0)),
            Vec2::new(10.5, 5.25)
        );
        // A tall anchored tile: anchor 2.5 up a 3-unit quad pins the base
        // near the cell — the top rises 2.5 above the centre, the base sits
        // 0.5 below it.
        let geom = [0.5, 2.5, 1.0, 3.0];
        assert_eq!(
            place(centre, geom, Vec2::new(0.0, 0.0)),
            Vec2::new(9.5, 4.5)
        );
        assert_eq!(
            place(centre, geom, Vec2::new(1.0, 1.0)),
            Vec2::new(10.5, 7.5)
        );
    }

    fn make_iso_tilemap(size: UVec2, tiles: Vec<Option<u16>>) -> Tilemap {
        Tilemap::with_tiles(
            Handle::<Tileset>::new(AssetId::new()),
            Handle::new(AssetId::new()),
            size,
            0,
            0,
            tiles,
        )
        .unwrap()
        .with_projection(crate::tilemap::Projection::Isometric)
    }

    #[test]
    fn iso_prepare_emits_back_to_front_cell_coords() {
        // 2x2 iso tilemap, all four tiles populated. The back-to-front order
        // by (gx + gy) ascending, with ties broken by gy then gx:
        //   (0,0) sum=0, (1,0) sum=1, (0,1) sum=1, (1,1) sum=2.
        // So cell_coords expected: [(0,0), (1,0), (0,1), (1,1)].
        // Tie-break: sum=1 → (1,0) gy=0 before (0,1) gy=1.
        let tilemap = make_iso_tilemap(
            UVec2::new(2, 2),
            vec![Some(10), Some(11), Some(12), Some(13)],
        );
        let tileset = make_tileset(UVec2::new(16, 16));
        let atlas = make_atlas(256, 256);
        let viewport = Rect2::new(Vec2::splat(-100.0), Vec2::splat(100.0));
        let result =
            prepare_tilemap(&tilemap, &tileset, &atlas, 0, Vec2::ZERO, 100.0, viewport).unwrap();

        assert_eq!(result.info.projection_kind, 1);
        assert_eq!(
            result.cell_coords.as_ref(),
            &[[0, 0], [1, 0], [0, 1], [1, 1]],
            "iso cells must be sorted back-to-front by (gx+gy), then gy, then gx"
        );
        assert_eq!(
            result.tile_buffer.as_ref(),
            &[10, 11, 12, 13],
            "tile_buffer must match cell_coords order"
        );
    }

    #[test]
    fn iso_prepare_skips_none_cells() {
        // Half-populated 2x2: (0,0)=Some, (1,0)=None, (0,1)=None, (1,1)=Some.
        // Only two quads should be emitted, in back-to-front order:
        // (0,0) then (1,1).
        let tilemap = make_iso_tilemap(UVec2::new(2, 2), vec![Some(7), None, None, Some(9)]);
        let tileset = make_tileset(UVec2::new(16, 16));
        let atlas = make_atlas(256, 256);
        let viewport = Rect2::new(Vec2::splat(-100.0), Vec2::splat(100.0));
        let result =
            prepare_tilemap(&tilemap, &tileset, &atlas, 0, Vec2::ZERO, 100.0, viewport).unwrap();

        assert_eq!(result.tile_buffer.len(), 2);
        assert_eq!(result.tile_buffer.as_ref(), &[7, 9]);
        assert_eq!(result.cell_coords.as_ref(), &[[0, 0], [1, 1]]);
    }

    #[test]
    fn iso_prepare_returns_none_when_all_visible_cells_are_empty() {
        let tilemap = make_iso_tilemap(UVec2::new(2, 2), vec![None; 4]);
        let tileset = make_tileset(UVec2::new(16, 16));
        let atlas = make_atlas(256, 256);
        let viewport = Rect2::new(Vec2::splat(-100.0), Vec2::splat(100.0));
        let result = prepare_tilemap(&tilemap, &tileset, &atlas, 0, Vec2::ZERO, 100.0, viewport);
        assert!(result.is_none());
    }

    #[test]
    fn iso_world_pos_formula_for_a_few_tiles() {
        // Iso centre at origin (0, 0), tile_world_size = (1, 0.5).
        // Tile (gx, gy) centre = ((gx-gy)*0.5, -(gx+gy)*0.25): rows grow
        // toward the viewer (down-screen), so cell (0, 0) is the far corner.
        let cases = [
            ((0, 0), (0.0, 0.0)),
            ((1, 0), (0.5, -0.25)),
            ((0, 1), (-0.5, -0.25)),
            ((2, 1), (0.5, -0.75)),
        ];
        let tw = 1.0_f32;
        let th = 0.5_f32;
        for ((gx, gy), (ex, ey)) in cases {
            let cx = (gx as f32 - gy as f32) * tw * 0.5;
            let cy = -(gx as f32 + gy as f32) * th * 0.5;
            assert!(
                (cx - ex).abs() < 1e-6,
                "iso x for ({gx},{gy}) = {cx}, expected {ex}"
            );
            assert!(
                (cy - ey).abs() < 1e-6,
                "iso y for ({gx},{gy}) = {cy}, expected {ey}"
            );
        }
    }

    #[test]
    fn orthogonal_prepare_uses_padded_cell_coords_buffer() {
        // Sanity: orthogonal tilemaps preserve their row-major tile buffer
        // and pad cell_coords to a single entry (storage buffer can't be
        // zero-sized but the shader doesn't read this buffer for ortho).
        let tilemap = make_tilemap(UVec2::new(2, 2), vec![Some(0); 4], 0, 0);
        let tileset = make_tileset(UVec2::new(16, 16));
        let atlas = make_atlas(256, 256);
        let viewport = Rect2::new(Vec2::splat(-100.0), Vec2::splat(100.0));
        let result =
            prepare_tilemap(&tilemap, &tileset, &atlas, 0, Vec2::ZERO, 100.0, viewport).unwrap();

        assert_eq!(result.info.projection_kind, 0);
        assert_eq!(result.tile_buffer.len(), 4);
        assert_eq!(
            result.cell_coords.as_ref(),
            &[[0, 0]],
            "ortho pad-one entry"
        );
    }
}
