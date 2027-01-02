//! CPU-side per-frame preparation for the tilemap render path.
//!
//! Two layers:
//! - [`prepare_tilemap`] — pure function, one tilemap layer at a time:
//!   visible-range cull (the half-open `[min_x..max_x, min_y..max_y]`
//!   rectangle of local cells), build the `TilemapInfo` uniform that carries
//!   it, derive a sort key. It never reads a cell: the vertex shader indexes
//!   the tilemap's resident cell grid directly. No World access; trivially
//!   unit-testable.
//! - [`prepare_tilemap_frame_system`] — `PreRender` system, runs over the
//!   whole World: picks the active `Camera2D`, walks every entity with
//!   `Tilemap2D + WorldTransform2D`, drives `prepare_tilemap` for each, and
//!   stores the sorted result in the [`TilemapPreparedFrame`] resource.
//!
//! The downstream GPU work — the resident cell grid and uniform/storage
//! buffer upload, atlas bind group construction, and `draw` emission — lives
//! in [`crate::gpu_frame`] and
//! [`crate::render_contributor::TILEMAP_DRAW_CONTRIBUTOR`] and consumes the
//! prepared frame each graph execute.

use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_app::SortLayer;
use acacia_core::engine::ToGlam;
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use acacia_core::{AssetId, Entity, FilterMode, Rect, Resource, TypedComponentTypeId};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_ecs::world::World;
use acacia_gpu::GpuTextureId;
use acacia_loader::{AssetServer, Handle};
use acacia_render2d::{SpriteAtlasTextures, SpriteNormalMapBindings, TextureAtlas, camera2d::PixelsPerUnit};
use bytemuck::{Pod, Zeroable};
use glam::Vec2;

use crate::sort::encode_tilemap_sort_key;
use crate::tilemap::Tilemap2D;
use crate::tileset::Tileset2D;
use crate::visible_range::{TileRange, visible_tile_range, visible_tile_range_iso, visible_tile_range_staggered};
use acacia_tilemap_core::TilemapStaggerAxis;
use acacia_tilemap_core::engine::{GridKind, GridLayout};

/// GPU uniform layout for one tilemap draw call.
///
/// Per-tile UV rects are uploaded separately as a storage-buffer table
/// indexed by tile id (see [`CollectedTilemap::tile_uvs`]). The cells come
/// from the tilemap's resident grid, row-major over its whole bounds; the
/// shader maps each drawn cell of the `range_origin + range_size` rectangle
/// into it through `grid_width`.
///
/// Total size: 64 bytes (a multiple of 16, satisfying wgpu's uniform-buffer
/// alignment requirements). Fields are pairs of 4-byte scalars or scalars
/// themselves, with explicit tail padding.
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
    /// TilemapProjection mode: `0 = Orthogonal`, `1 = Isometric`,
    /// `2 = Staggered`, `3 = Hexagonal`. Matches
    /// [`TilemapProjection`](crate::TilemapProjection) (cast via `as u32`).
    /// The shader branches on this to pick the draw order and the
    /// world-placement formula.
    pub projection_kind: u32,
    /// Row stride of the resident cell grid: the width of the tilemap's
    /// bounds.
    pub grid_width: u32,
    /// A hexagon's flat side along the stagger axis in world units; zero
    /// for every other projection.
    pub hex_side: f32,
    /// The stagger of a staggered or hexagonal layer: bit
    /// [`Self::STAGGER_AXIS_X`] when columns alternate, bit
    /// [`Self::STAGGER_FIRST_SHIFTED`] when the bounds' first line shifts.
    /// Zero for the other projections.
    pub stagger: u32,
    /// Effective [`acacia_app::SortLayer`] index (`0..=255`) written to
    /// `@location(1).a` in lit 2D passes.
    pub sort_layer: u32,
}

impl TilemapInfo {
    /// [`Self::stagger`] bit: columns alternate rather than rows.
    pub const STAGGER_AXIS_X: u32 = 1;
    /// [`Self::stagger`] bit: the first row or column of the bounds shifts.
    pub const STAGGER_FIRST_SHIFTED: u32 = 2;

    /// The local cells this draw covers.
    pub fn range(&self) -> TileRange {
        TileRange {
            min_x: self.range_origin[0],
            max_x: self.range_origin[0] + self.range_size[0],
            min_y: self.range_origin[1],
            max_y: self.range_origin[1] + self.range_size[1],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TilemapUploadKeys {
    pub info: TilemapInfoKey,
    pub tile_uvs: TilemapLookupTableKey,
    pub tile_geom: TilemapGeometryTableKey,
}

impl TilemapUploadKeys {
    /// Keys for a tilemap drawn with its tileset's unanimated lookup tables
    /// (`animation_step` 0). [`prepare_tilemap_frame_system`] swaps in the
    /// animated tables' keys for tilesets with animated tiles.
    pub fn from_info(info: &TilemapInfo, tileset: AssetId, atlas: AssetId, tile_count: u32) -> Self {
        let info_key = TilemapInfoKey::new(info);
        Self {
            info: info_key,
            tile_uvs: TilemapLookupTableKey {
                tileset,
                atlas,
                atlas_size_px: info_key.atlas_size_px,
                tile_count,
                animation_step: 0,
            },
            tile_geom: TilemapGeometryTableKey {
                tileset,
                tile_world_size: info_key.tile_world_size,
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
    pub grid_width: u32,
    pub hex_side: u32,
    pub stagger: u32,
    pub sort_layer: u32,
}

impl TilemapInfoKey {
    /// The bits of every field of `info`.
    pub(crate) fn new(info: &TilemapInfo) -> Self {
        Self {
            origin: [info.origin[0].to_bits(), info.origin[1].to_bits()],
            tile_world_size: [info.tile_world_size[0].to_bits(), info.tile_world_size[1].to_bits()],
            range_origin: info.range_origin,
            range_size: info.range_size,
            atlas_size_px: [info.atlas_size_px[0].to_bits(), info.atlas_size_px[1].to_bits()],
            tile_uv_count: info.tile_uv_count,
            projection_kind: info.projection_kind,
            grid_width: info.grid_width,
            hex_side: info.hex_side.to_bits(),
            stagger: info.stagger,
            sort_layer: info.sort_layer,
        }
    }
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
    /// The tilemap entity, whose `Tilemap2D` cells the GPU grid mirrors.
    pub entity: Entity,
    pub sort_key: u128,
    /// The draw's uniform. Its `range_origin + range_size` rectangle is the
    /// visible cells: the shader draws each of them, row-major for
    /// orthogonal layers and back-to-front for the others (isometric: lower
    /// `grid_x + grid_y` first, then lower `grid_y`; staggered and hexagonal:
    /// row by row, a column-staggered row's raised columns before its
    /// lowered ones), and collapses empty cells to degenerate triangles.
    pub info: TilemapInfo,
    /// Per-tile UV table, indexed by tile id. Each entry is
    /// `[u_min, v_min, u_max, v_max]` in normalized atlas coordinates
    /// (`sprite_rect / atlas_size`). The shader looks up the rect for each
    /// visible cell's `tile_id` and interpolates across the quad corners.
    /// An animated tile's entry is the rect of its current frame's tile (see
    /// [`TileDef2D::animation`](crate::tileset::TileDef2D::animation)).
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
    pub atlas_texture: Option<GpuTextureId>,
    /// Sampler filter mode resolved from the tileset's `TextureAtlas`.
    pub atlas_filter_mode: FilterMode,
    /// Optional uploaded companion normal-map GPU texture for lit passes.
    pub normal_texture: Option<GpuTextureId>,
    /// Depth-sorting mode resolved from the tilemap entity's marker components.
    pub sort_mode: TilemapSortMode,
    /// Per-slice draw ranges and sort keys when `sort_mode != TilemapSortMode::None`.
    /// Empty for unsorted tilemaps, which use the single full-range draw path.
    pub draw_slices: Vec<TilemapDrawSlice>,
    /// Per-frame dense atlas index (also encoded into `sort_key`).
    pub atlas_index: u32,
    /// Convenience access to the tileset handle. Re-emitted so the consuming
    /// system doesn't have to look it up again.
    pub tileset: Handle<Tileset2D>,
}

impl CollectedTilemap {
    /// Cells the draw covers, the visible range's area. Tilemaps whose
    /// viewport doesn't intersect the grid drop out of the draw list
    /// entirely.
    pub fn visible_cell_count(&self) -> usize {
        self.info.range().cell_count()
    }

    /// Occupied cells of `tilemap` inside the visible range. A diagnostic:
    /// drawing never reads the cells on the CPU.
    pub fn occupied_cell_count(&self, tilemap: &Tilemap2D) -> usize {
        let range = self.info.range();
        let stride = tilemap.cell_bounds().size().x as usize;
        (range.min_y..range.max_y)
            .filter_map(|row| {
                let base = row as usize * stride;
                tilemap
                    .tiles()
                    .get(base + range.min_x as usize..base + range.max_x as usize)
            })
            .flatten()
            .filter(|cell| !cell.is_empty())
            .count()
    }

    /// Point the draw at `range`, keeping the rest of the prepared tilemap.
    fn set_range(&mut self, range: TileRange) {
        self.info.range_origin = [range.min_x, range.min_y];
        self.info.range_size = [range.width(), range.height()];
        self.upload_keys.info = TilemapInfoKey::new(&self.info);
    }

    /// Light the tilemap on `sort_layer` instead of its own layer.
    fn set_lit_sort_layer(&mut self, sort_layer: SortLayer) {
        self.info.sort_layer = u32::from(sort_layer.index());
        self.upload_keys.info = TilemapInfoKey::new(&self.info);
    }
}

struct TilemapPreparation<'a> {
    entity: Entity,
    tilemap: &'a Tilemap2D,
    tileset: &'a Tileset2D,
    atlas: &'a TextureAtlas,
    atlas_index: u32,
    world_origin: Vec2,
    pixels_per_unit: f32,
}

struct TilemapPreparedTables {
    range: TileRange,
    tile_geom: Arc<[[f32; 4]]>,
    tile_uvs: Arc<[[f32; 4]]>,
}

/// Pure CPU prep: compute the visible range and build the uniform. Returns
/// `None` when the tilemap is degenerate (zero-size grid, zero-size tiles)
/// or when the viewport doesn't intersect the tilemap — the render feature
/// filters these out before issuing a draw call.
///
/// The `world_origin` argument is the tilemap entity's `WorldTransform2D`
/// position; tilemap rotation/scale are not supported by the
/// visible-range formula and are silently ignored here.
///
/// Every tile draws its own image: tile animation needs the shared clock, so
/// [`prepare_tilemap_frame_system`] resolves it.
#[allow(clippy::too_many_arguments)]
pub fn prepare_tilemap(
    entity: Entity,
    tilemap: &Tilemap2D,
    tileset: &Tileset2D,
    atlas: &TextureAtlas,
    atlas_index: u32,
    world_origin: Vec2,
    pixels_per_unit: f32,
    viewport: Rect,
) -> Option<CollectedTilemap> {
    prepare_tilemap_in_viewport(
        TilemapPreparation {
            entity,
            tilemap,
            tileset,
            atlas,
            atlas_index,
            world_origin,
            pixels_per_unit,
        },
        viewport,
    )
}

fn prepare_tilemap_in_viewport(preparation: TilemapPreparation<'_>, viewport: Rect) -> Option<CollectedTilemap> {
    let layout = render_layout(preparation.tilemap, preparation.tileset, preparation.pixels_per_unit);
    let tile_geom: Arc<[[f32; 4]]> = build_tile_geom_table(preparation.tileset, layout.size()).into();
    let range = tilemap_visible_range(
        preparation.tilemap,
        preparation.world_origin,
        &layout,
        viewport,
        tile_geom.as_ref(),
    );
    let tile_uvs: Arc<[[f32; 4]]> = build_tile_uv_table(preparation.tileset, preparation.atlas).into();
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
        entity,
        tilemap,
        tileset,
        atlas,
        atlas_index,
        world_origin,
        pixels_per_unit,
    } = preparation;
    let TilemapPreparedTables {
        range,
        tile_geom,
        tile_uvs,
    } = tables;
    if tilemap.is_empty() {
        return None;
    }
    let layout = render_layout(tilemap, tileset, pixels_per_unit);
    if range.is_empty() {
        return None;
    }

    let info = TilemapInfo {
        origin: cell_bounds_origin(tilemap, world_origin, &layout).into(),
        tile_world_size: layout.size().into(),
        range_origin: [range.min_x, range.min_y],
        range_size: [range.width(), range.height()],
        atlas_size_px: [atlas.width().max(1) as f32, atlas.height().max(1) as f32],
        tile_uv_count: tileset.tiles.len() as u32,
        projection_kind: tilemap.projection() as u32,
        grid_width: tilemap.cell_bounds().size().x as u32,
        hex_side: layout.side(),
        stagger: stagger_bits(tilemap, &layout),
        sort_layer: u32::from(tilemap.sort_layer().index()),
    };
    let upload_keys = TilemapUploadKeys::from_info(
        &info,
        tilemap.tileset().id(),
        tileset.atlas.id(),
        tileset.tiles.len() as u32,
    );

    Some(CollectedTilemap {
        entity,
        sort_key: encode_tilemap_sort_key(tilemap.sort_layer(), tilemap.sort_order(), atlas_index),
        info,
        tile_uvs,
        tile_geom,
        upload_keys,
        atlas_asset: tileset.atlas.id(),
        atlas_texture: acacia_render2d::engine::atlas_gpu_texture(atlas),
        atlas_filter_mode: atlas.filter_mode(),
        normal_texture: None,
        sort_mode: TilemapSortMode::None,
        draw_slices: Vec::new(),
        atlas_index,
        tileset: tilemap.tileset_handle().clone(),
    })
}

/// Build the per-tile UV lookup table by normalising each
/// [`TileDef2D::sprite_rect`] against the atlas pixel dimensions. The result
/// is indexed by tile id (entry `i` corresponds to `tileset.tiles[i]`).
///
/// Returns a single zero-filled entry when the tileset has no tile defs —
/// wgpu storage buffers cannot be zero-sized, and any cell carrying a
/// tile id at this point would render as empty regardless (`tile_uv_count
/// == 0` short-circuits the shader's lookup).
pub fn build_tile_uv_table(tileset: &Tileset2D, atlas: &TextureAtlas) -> Vec<[f32; 4]> {
    let inv_w = 1.0 / atlas.width().max(1) as f32;
    let inv_h = 1.0 / atlas.height().max(1) as f32;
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
                t.sprite_rect.min().x * inv_w,
                t.sprite_rect.min().y * inv_h,
                t.sprite_rect.max().x * inv_w,
                t.sprite_rect.max().y * inv_h,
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
/// A tile whose `TileDef2D::anchor` is `None` anchors at the sprite rect's
/// centre, which for a cell-sized rect reproduces uniform cell rendering.
/// A tile with `TileDef2D::draw` off gets the zero entry: its quad has no
/// area, so its cells draw nothing.
pub fn build_tile_geom_table(tileset: &Tileset2D, tile_world_size: Vec2) -> Vec<[f32; 4]> {
    if tileset.tiles.is_empty() {
        return vec![[0.0; 4]];
    }
    // World units per source-image pixel, derived from how the cell's pixel
    // size maps onto its world size so oversized rects scale consistently
    // with their grid.
    let scale = tile_world_size / Vec2::new(tileset.tile_size().x.max(1) as f32, tileset.tile_size().y.max(1) as f32);
    tileset
        .tiles
        .iter()
        .map(|t| {
            if !t.draw {
                return [0.0; 4];
            }
            let size_px = t.sprite_rect.max() - t.sprite_rect.min();
            let world_size = size_px.to_glam() * scale;
            let anchor_off = t.anchor.unwrap_or((size_px * 0.5).to_glam()) * scale;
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
    layout: &GridLayout,
    viewport: Rect,
    tile_geom: &[[f32; 4]],
) -> TileRange {
    let overhang = max_tile_overhang(tile_geom, layout.size());
    tilemap_visible_range_with_overhang(tilemap, world_origin, layout, viewport, overhang)
}

fn tilemap_visible_range_with_overhang(
    tilemap: &Tilemap2D,
    world_origin: Vec2,
    layout: &GridLayout,
    viewport: Rect,
    overhang: Vec2,
) -> TileRange {
    // Oversized/anchored tiles draw beyond their cell's bounding box, so a
    // cell can be off-screen while its quad is visible. Inflate the cull
    // viewport by the tileset's worst-case overhang before deriving the
    // tile range the draw covers.
    let cull_viewport =
        acacia_core::engine::rect_between(viewport.min().to_glam() - overhang, viewport.max().to_glam() + overhang);
    let origin = cell_bounds_origin(tilemap, world_origin, layout);
    let grid_size = tilemap.cell_bounds().size().to_glam().as_uvec2();
    let tile_world_size = layout.size();
    match layout.kind() {
        GridKind::Square => visible_tile_range(origin, tile_world_size, grid_size, cull_viewport),
        GridKind::Isometric => visible_tile_range_iso(origin, tile_world_size, grid_size, cull_viewport),
        GridKind::Staggered(stagger) | GridKind::Hexagonal(stagger) => {
            let reach = tile_world_size * 0.5 + layout.shift(stagger).abs();
            visible_tile_range_staggered(origin, layout.pitch(stagger), reach, grid_size, cull_viewport)
        }
    }
}

/// The layout the renderer draws `tilemap` with: `tileset`'s tiles at
/// `pixels_per_unit`, kept positive.
fn render_layout(tilemap: &Tilemap2D, tileset: &Tileset2D, pixels_per_unit: f32) -> GridLayout {
    tilemap.grid(tileset.tile_size, pixels_per_unit.abs().max(f32::EPSILON))
}

/// World position the shader places local cell index `(0, 0)` from, the
/// min cell of the tilemap's bounds: its centre on the isometric grid, its
/// min corner on the square one, and on staggered and hexagonal layers the
/// centre it would have if its line did not shift. The render path indexes
/// the dense cells from that min cell, so it shifts the transform origin by
/// the min cell's offset from cell `(0, 0)`.
fn cell_bounds_origin(tilemap: &Tilemap2D, world_origin: Vec2, layout: &GridLayout) -> Vec2 {
    let min = tilemap.cell_bounds().min();
    world_origin
        + match layout.stagger() {
            Some(stagger) => layout.line_start(stagger, min.to_glam()).0,
            None => layout.offset(min.to_glam()),
        }
}

/// [`TilemapInfo::stagger`] for `tilemap` drawn on `layout`.
fn stagger_bits(tilemap: &Tilemap2D, layout: &GridLayout) -> u32 {
    let Some(stagger) = layout.stagger() else {
        return 0;
    };
    let mut bits = 0;
    if stagger.axis == TilemapStaggerAxis::X {
        bits |= TilemapInfo::STAGGER_AXIS_X;
    }
    if stagger.shifts(stagger.line(tilemap.cell_bounds().min().to_glam())) {
        bits |= TilemapInfo::STAGGER_FIRST_SHIFTED;
    }
    bits
}

mod animation;
mod slices;
mod system;

pub(crate) use slices::build_tilemap_draw_slices;
pub use slices::{TilemapDrawSlice, TilemapSortMode};
pub(crate) use system::prepare_tilemap_frame;
pub use system::{TilemapFramePrepCache, TilemapFramePrepScratch, TilemapPreparedFrame, prepare_tilemap_frame_system};
#[cfg(test)]
use system::{tilemap_geometry_table_key, tilemap_lookup_table_key, tilemap_prepared_cache_key};

#[cfg(test)]
#[path = "tests/frame_prep/mod.rs"]
mod tests;
