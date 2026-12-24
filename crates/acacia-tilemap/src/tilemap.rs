//! `Tilemap2D` runtime component.
//!
//! A `Tilemap2D` references a [`Tileset2D`] asset, carries
//! cell bounds, the dense row-major tiles inside them, and sort metadata.
//! Multiple `Tilemap2D` components on separate entities make up
//! multi-layer scenes (ground, decoration, foreground).
//!
//! `tile_data` is a runtime-only handle that points at the [`TileData2D`]
//! binary asset whose contents fill the `tiles` array. The descriptor (see
//! `tilemap_serde`) parses the asset reference from the node file; a
//! hydration system attaches the decoded data to the component once the
//! asset is loaded. The handle field is not part of the public data
//! shape but mirrors the way `acacia-render2d::SpriteRenderer` carries
//! `Handle<Sprite>` alongside the data fields.

use acacia_core::{Color, RectInt};
use acacia_ecs::Component;
use acacia_loader::Handle;
use glam::{IVec2, Vec2};

use crate::tile_data::{TileCell2D, TileData2D, TileDataLenMismatch, TilemapBoundsError2D};
use crate::tileset::Tileset2D;

#[cfg(feature = "physics-2d")]
mod collision_dirty;
#[cfg(any(feature = "render", feature = "physics-2d"))]
pub(crate) mod dirty_marks;
mod tint;

pub use tint::TilemapTintError;

#[cfg(all(test, feature = "physics-2d"))]
#[path = "tests/tilemap/collision_tracking_tests/mod.rs"]
mod collision_tracking_tests;
#[cfg(all(test, feature = "render"))]
#[path = "tests/tilemap/render_rows_tests/mod.rs"]
mod render_rows_tests;

#[cfg(feature = "physics-2d")]
pub use collision_dirty::{TILEMAP_COLLISION_CHUNK_SIZE, TilemapCollisionChunk};
#[cfg(feature = "render")]
use dirty_marks::DirtyHistory;
#[cfg(any(feature = "render", feature = "physics-2d"))]
use dirty_marks::{DirtyInvalidation, DirtyMarks};

/// World-space projection mode for a tilemap layer.
///
/// `Orthogonal` is the default: tile `(gx, gy)`'s min corner lives at
/// `origin + (gx, gy) * tile_world_size`. Cells form a regular grid and
/// never overlap, so draw order within a layer is irrelevant.
///
/// `Isometric` projects tile coordinates onto a diamond grid:
/// tile `(gx, gy)`'s centre lives at
/// `origin + ((gx - gy) * tw / 2, -(gx + gy) * th / 2)` where
/// `(tw, th) = tile_world_size` — rows grow toward the viewer (down-screen
/// in a +Y-up world), matching the flare/Tiled iso convention. Cells overlap
/// vertically, so the renderer emits them back-to-front (lower `gx + gy`
/// first) via CPU-side sorting.
/// Visible-range culling expands the orthogonal bbox by ±1 cell to cover
/// diamond overlap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum TilemapProjection {
    #[default]
    Orthogonal,
    Isometric,
}

impl TilemapProjection {
    /// Tilemap-local world position of `cell`'s centre.
    ///
    /// Orthogonal: the tilemap origin is cell `(0, 0)`'s *min corner*, so the
    /// centre is `(cell + 0.5) * tile_world_size`. Isometric: the origin is
    /// cell `(0, 0)`'s *centre* and the grid maps through
    /// [`iso_grid_to_local`]. Pure math — `cell` may lie outside the grid.
    pub fn cell_centre_local(self, cell: IVec2, tile_world_size: Vec2) -> Vec2 {
        let g = Vec2::new(cell.x as f32, cell.y as f32);
        match self {
            TilemapProjection::Orthogonal => (g + Vec2::splat(0.5)) * tile_world_size,
            TilemapProjection::Isometric => iso_grid_to_local(g, tile_world_size),
        }
    }

    /// Tilemap-local offset from cell `(0, 0)` to `cell`. Both projections
    /// are linear in the cell, so this is the offset between any two cells
    /// `cell` apart.
    #[cfg(any(feature = "render", feature = "physics-2d"))]
    pub(crate) fn cell_offset_local(self, cell: IVec2, tile_world_size: Vec2) -> Vec2 {
        let g = cell.as_vec2();
        match self {
            TilemapProjection::Orthogonal => g * tile_world_size,
            TilemapProjection::Isometric => iso_grid_to_local(g, tile_world_size),
        }
    }

    /// Cell containing the tilemap-local point `local`. Inverse of
    /// [`Self::cell_centre_local`] in the sense that a cell's centre always
    /// maps back to that cell.
    ///
    /// Orthogonal cells own their min edges (`floor`); isometric cells are
    /// the diamonds centred on integer grid coordinates (`round`, so points
    /// exactly on a diamond edge resolve half-away-from-zero). Pure math —
    /// the result may lie outside the grid.
    pub fn cell_from_local(self, local: Vec2, tile_world_size: Vec2) -> IVec2 {
        let g = match self {
            TilemapProjection::Orthogonal => (local / tile_world_size).floor(),
            TilemapProjection::Isometric => iso_local_to_grid(local, tile_world_size).round(),
        };
        IVec2::new(g.x as i32, g.y as i32)
    }
}

/// Map continuous grid coordinates to tilemap-local world units for an
/// isometric layer. Cell `(gx, gy)`'s diamond is the image of the centred
/// unit square `[gx-½, gx+½] × [gy-½, gy+½]` under this map; matches the
/// shader's quad-placement formula (rows grow toward the viewer, down-screen
/// in a +Y-up world).
pub fn iso_grid_to_local(g: Vec2, tile_world_size: Vec2) -> Vec2 {
    Vec2::new(
        (g.x - g.y) * tile_world_size.x * 0.5,
        -(g.x + g.y) * tile_world_size.y * 0.5,
    )
}

/// Inverse of [`iso_grid_to_local`]: continuous grid coordinates of a
/// tilemap-local point. `tile_world_size` must be non-zero on both axes.
pub fn iso_local_to_grid(local: Vec2, tile_world_size: Vec2) -> Vec2 {
    Vec2::new(
        local.x / tile_world_size.x - local.y / tile_world_size.y,
        -local.y / tile_world_size.y - local.x / tile_world_size.x,
    )
}

/// Tilemap2D layer component. One entity per visual layer.
///
/// The cells are dense inside [`Self::cell_bounds`] and grow with them:
/// setting a tile outside the bounds grows them to hold it, and every cell
/// outside them reads as empty.
#[derive(Debug, Clone, Component)]
#[component(enableable)]
pub struct Tilemap2D {
    tileset: Handle<Tileset2D>,
    /// Handle to the binary tile grid asset. Until hydration, the bounds and
    /// cells are whatever the tilemap was built with, empty after loading a
    /// node.
    tile_data: Handle<TileData2D>,
    /// The cell bounds and the row-major cells inside them; the tilemap
    /// edits them as a [`TileData2D`] grid.
    cells: TileData2D,
    sort_layer: u8,
    sort_order: i16,
    /// World-space projection mode (orthogonal grid vs. isometric diamond).
    /// Programmatic constructors initialize it to `Orthogonal`.
    projection: TilemapProjection,
    /// The colors a cell's tint indexes, see [`Self::tint_palette`].
    tint_palette: Vec<Color>,
    /// The layer color every tile multiplies by, see [`Self::color`].
    color: Color,
    /// Runtime content revision. Mutating tile data or render-affecting
    /// tilemap metadata through Tilemap2D methods increments this so render
    /// upload code can skip unchanged buffers without scanning tile payloads.
    revision: u64,
    #[cfg(feature = "physics-2d")]
    collision_dirty: DirtyMarks<TilemapCollisionChunk>,
    /// Local rows whose cells changed, so the renderer rewrites only those
    /// rows of its resident cell grid.
    #[cfg(feature = "render")]
    render_rows: DirtyMarks<u32>,
    /// The history `render_rows` describes; a clone starts its own.
    #[cfg(feature = "render")]
    render_history: DirtyHistory,
}

impl Tilemap2D {
    /// Tilemap with `bounds` and every cell empty. The hydration system
    /// replaces the bounds and cells once the referenced [`TileData2D`] asset
    /// loads.
    pub fn empty(
        tileset: Handle<Tileset2D>,
        tile_data: Handle<TileData2D>,
        bounds: RectInt,
        sort_layer: u8,
        sort_order: i16,
    ) -> Self {
        Self {
            tileset,
            tile_data,
            cells: TileData2D::new(bounds, vec![TileCell2D::EMPTY; bounds.cell_count()])
                .expect("one empty cell per bounds cell"),
            sort_layer,
            sort_order,
            projection: TilemapProjection::Orthogonal,
            tint_palette: Vec::new(),
            color: Color::WHITE,
            revision: 1,
            #[cfg(feature = "physics-2d")]
            collision_dirty: DirtyMarks::all(1),
            #[cfg(feature = "render")]
            render_rows: DirtyMarks::all(1),
            #[cfg(feature = "render")]
            render_history: DirtyHistory::new(),
        }
    }

    /// Construct from pre-decoded cells, row-major inside `bounds`. Returns
    /// [`TileDataLenMismatch`] unless there is one cell per bounds cell.
    pub fn with_tiles(
        tileset: Handle<Tileset2D>,
        tile_data: Handle<TileData2D>,
        bounds: RectInt,
        sort_layer: u8,
        sort_order: i16,
        tiles: Vec<TileCell2D>,
    ) -> Result<Self, TileDataLenMismatch> {
        Ok(Self {
            tileset,
            tile_data,
            cells: TileData2D::new(bounds, tiles)?,
            sort_layer,
            sort_order,
            projection: TilemapProjection::Orthogonal,
            tint_palette: Vec::new(),
            color: Color::WHITE,
            revision: 1,
            #[cfg(feature = "physics-2d")]
            collision_dirty: DirtyMarks::all(1),
            #[cfg(feature = "render")]
            render_rows: DirtyMarks::all(1),
            #[cfg(feature = "render")]
            render_history: DirtyHistory::new(),
        })
    }

    /// Set the projection mode in-place and return `self` for chaining.
    pub fn with_projection(mut self, projection: TilemapProjection) -> Self {
        self.set_projection(projection);
        self
    }

    pub fn tileset(&self) -> &Handle<Tileset2D> {
        &self.tileset
    }

    pub fn tile_data(&self) -> &Handle<TileData2D> {
        &self.tile_data
    }

    /// The cells the tilemap stores. Every cell outside them is empty.
    pub fn cell_bounds(&self) -> RectInt {
        self.cells.cell_bounds()
    }

    /// The cells inside [`Self::cell_bounds`], row-major, x fastest.
    pub fn tiles(&self) -> &[TileCell2D] {
        self.cells.tiles()
    }

    pub fn projection(&self) -> TilemapProjection {
        self.projection
    }

    pub fn sort_layer(&self) -> u8 {
        self.sort_layer
    }

    pub fn set_sort_layer(&mut self, sort_layer: u8) {
        if self.sort_layer != sort_layer {
            self.sort_layer = sort_layer;
            self.bump_revision();
        }
    }

    pub fn with_sort_layer(mut self, sort_layer: u8) -> Self {
        self.set_sort_layer(sort_layer);
        self
    }

    pub fn sort_order(&self) -> i16 {
        self.sort_order
    }

    pub fn set_sort_order(&mut self, sort_order: i16) {
        if self.sort_order != sort_order {
            self.sort_order = sort_order;
            self.bump_revision();
        }
    }

    pub fn with_sort_order(mut self, sort_order: i16) -> Self {
        self.set_sort_order(sort_order);
        self
    }

    pub(crate) fn content_revision(&self) -> u64 {
        self.revision
    }

    pub fn set_projection(&mut self, projection: TilemapProjection) {
        if self.projection != projection {
            self.projection = projection;
            self.bump_revision();
            #[cfg(feature = "physics-2d")]
            self.collision_dirty.mark_all(self.revision);
        }
    }

    pub fn set_tileset(&mut self, tileset: Handle<Tileset2D>) {
        self.tileset = tileset;
        self.bump_revision();
        #[cfg(feature = "physics-2d")]
        self.collision_dirty.mark_all(self.revision);
    }

    pub fn set_tile_data(&mut self, tile_data: Handle<TileData2D>) {
        self.tile_data = tile_data;
        self.bump_revision();
        #[cfg(feature = "physics-2d")]
        self.collision_dirty.mark_all(self.revision);
    }

    /// Select a tile-data asset for an animated tilemap frame. The bounds
    /// and cells are cleared until hydration applies the selected asset,
    /// which carries the frame's own bounds.
    pub fn set_tile_data_frame(&mut self, tile_data: Handle<TileData2D>) {
        if self.tile_data.id() == tile_data.id() {
            return;
        }
        self.tile_data = tile_data;
        self.cells = TileData2D::default();
        self.bounds_changed();
    }

    /// Number of cells inside [`Self::cell_bounds`].
    pub fn cell_count(&self) -> usize {
        self.cell_bounds().cell_count()
    }

    /// True when the bounds hold no cell, so the tilemap draws nothing.
    pub fn is_empty(&self) -> bool {
        self.cell_bounds().is_empty()
    }

    /// Index of `cell` in [`Self::tiles`], or `None` outside the bounds.
    #[cfg(test)]
    pub(crate) fn linear_index(&self, cell: IVec2) -> Option<usize> {
        self.cell_bounds().index_of(cell)
    }

    /// Tile at `cell`. Cells outside the bounds read as an empty cell.
    pub fn get_tile(&self, cell: IVec2) -> TileCell2D {
        self.cells.get_tile(cell)
    }

    pub fn cell_has_navigation(&self, cell: IVec2, tileset: &Tileset2D) -> bool {
        self.get_tile(cell)
            .tile_id()
            .is_some_and(|id| self.tile_has_navigation(id, tileset))
    }

    pub fn tile_has_navigation(&self, tile_id: u32, tileset: &Tileset2D) -> bool {
        usize::try_from(tile_id)
            .ok()
            .and_then(|id| tileset.tiles.get(id))
            .is_some_and(|def| def.navigation.is_some())
    }

    /// Set the tile at `cell`. A tile outside the bounds grows them to hold
    /// it; clearing a cell outside them changes nothing. Fails only when the
    /// grown bounds cannot be held, see [`TilemapBoundsError2D`].
    pub fn set_tile(&mut self, cell: IVec2, tile: TileCell2D) -> Result<(), TilemapBoundsError2D> {
        #[cfg(any(feature = "render", feature = "physics-2d"))]
        let before = self.cell_bounds();
        if !self.cells.set_tile(cell, tile)? {
            return Ok(());
        }
        #[cfg(any(feature = "render", feature = "physics-2d"))]
        if self.cell_bounds() != before {
            self.bounds_changed();
            return Ok(());
        }
        self.bump_revision();
        #[cfg(any(feature = "render", feature = "physics-2d"))]
        let local = (cell - before.min()).as_uvec2();
        #[cfg(feature = "physics-2d")]
        self.collision_dirty
            .mark(TilemapCollisionChunk::from_tile(local.x, local.y), self.revision);
        #[cfg(feature = "render")]
        self.render_rows.mark(local.y, self.revision);
        Ok(())
    }

    /// Change the bounds to `bounds`, keeping the cells inside both and
    /// dropping the cells outside the new ones. Fails, leaving the tilemap
    /// unchanged, when the new cells cannot be allocated.
    pub fn resize_bounds(&mut self, bounds: RectInt) -> Result<(), TilemapBoundsError2D> {
        if self.cells.resize_bounds(bounds)? {
            self.bounds_changed();
        }
        Ok(())
    }

    /// Shrink the bounds to the smallest rectangle that holds every tile, or
    /// to the empty rectangle at the origin when no cell holds one. Fails,
    /// leaving the tilemap unchanged, when the cells cannot be allocated.
    pub fn compress_bounds(&mut self) -> Result<(), TilemapBoundsError2D> {
        if self.cells.compress_bounds()? {
            self.bounds_changed();
        }
        Ok(())
    }

    /// Replace the bounds and cells with a freshly loaded [`TileData2D`]
    /// payload.
    pub(crate) fn replace_tile_data(&mut self, data: &TileData2D) {
        if self.cells != *data {
            self.cells = data.clone();
            self.bounds_changed();
        }
    }

    #[cfg(feature = "physics-2d")]
    pub(crate) fn collision_invalidation_since(&self, revision: u64) -> DirtyInvalidation<TilemapCollisionChunk> {
        self.collision_dirty.since(revision)
    }

    /// Local rows whose cells changed after `revision`. `None` means no cell
    /// changed, though the revision may have moved for other metadata.
    #[cfg(feature = "render")]
    pub(crate) fn render_rows_since(&self, revision: u64) -> DirtyInvalidation<u32> {
        self.render_rows.since(revision)
    }

    /// The history [`Self::render_rows_since`] answers for. Edits keep it;
    /// every built or cloned tilemap has its own, so rows since a revision
    /// observed on another history say nothing about this tilemap's cells.
    #[cfg(feature = "render")]
    pub(crate) fn render_history(&self) -> u64 {
        self.render_history.id()
    }

    /// Bookkeeping after the bounds or every cell may have changed.
    fn bounds_changed(&mut self) {
        self.bump_revision();
        #[cfg(feature = "physics-2d")]
        self.collision_dirty.mark_all(self.revision);
        #[cfg(feature = "render")]
        self.render_rows.mark_all(self.revision);
    }

    fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1).max(1);
    }
}

#[cfg(test)]
#[path = "tests/tilemap/mod.rs"]
mod tests;
