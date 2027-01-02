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

use crate::engine::tilemap2d::Tilemap2DHandles;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::AssetRef;
use acacia_core::engine::{ToGlam, ToScript, glam_slice};
use acacia_core::{Color, Entity, RectInt, Vector2, Vector2Int};
use acacia_ecs::Component;
use acacia_loader::Handle;
use glam::IVec2;

use crate::auto_tile::{check_grown_bounds_2d, map_bounds_error_2d, solve_auto_tiles_2d};
use crate::tile_data::{TileCell2D, TileData2D, TileDataLenMismatch, TilemapBoundsError2D};
use crate::tileset::Tileset2D;
use acacia_tilemap_core::engine::{GridKind, GridLayout, SceneTileInstances, Stagger};
use acacia_tilemap_core::{AutoTileError, TilemapStaggerAxis, TilemapStaggerIndex};

#[cfg(any(feature = "physics-2d", feature = "lighting-2d"))]
mod collision_dirty;
#[cfg(any(feature = "render", feature = "physics-2d", feature = "lighting-2d"))]
pub(crate) mod dirty_marks;
mod tint;

pub use tint::TilemapTintError;

#[cfg(all(test, any(feature = "physics-2d", feature = "lighting-2d")))]
#[path = "tests/tilemap/collision_tracking_tests/mod.rs"]
mod collision_tracking_tests;
#[cfg(all(test, feature = "render"))]
#[path = "tests/tilemap/render_rows_tests/mod.rs"]
mod render_rows_tests;

#[cfg(any(feature = "physics-2d", feature = "lighting-2d"))]
pub(crate) use collision_dirty::TilemapChunkDependencies;
#[cfg(any(feature = "physics-2d", feature = "lighting-2d"))]
pub use collision_dirty::{TILEMAP_COLLISION_CHUNK_SIZE, TilemapCollisionChunk};
#[cfg(any(feature = "render", feature = "physics-2d", feature = "lighting-2d"))]
use dirty_marks::{DirtyHistory, DirtyInvalidation, DirtyMarks};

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
///
/// `Staggered` lays diamonds in offset rows or columns, and `Hexagonal`
/// lays hexagons the same way: [`Tilemap2D::stagger_axis`] picks rows or
/// columns, [`Tilemap2D::stagger_index`] which of them shift by half a cell,
/// and [`Tilemap2D::hex_side_length`] the hexagon's flat side, as Tiled
/// stores them. Cell `(0, 0)`'s centre is the origin and rows grow
/// down-screen; the renderer draws back-to-front.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum TilemapProjection {
    #[default]
    Orthogonal,
    Isometric,
    Staggered,
    Hexagonal,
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
    sort_layer: SortLayer,
    sort_order: SortOrder,
    /// World-space projection mode. Programmatic constructors initialize it
    /// to `Orthogonal`.
    projection: TilemapProjection,
    /// The colors a cell's tint indexes, see [`Self::tint_palette`].
    tint_palette: Vec<Color>,
    /// The layer color every tile multiplies by, see [`Self::color`].
    color: Color,
    /// The stagger settings of `Staggered` and `Hexagonal` projections; the
    /// other projections keep and ignore them.
    stagger_axis: TilemapStaggerAxis,
    stagger_index: TilemapStaggerIndex,
    /// A hexagon's flat side along the stagger axis, in tileset pixels.
    hex_side_length: u32,
    /// Seed mixed with cell coordinates to break weighted auto-tile ties deterministically.
    auto_tile_seed: u64,
    /// Runtime content revision. Mutating tile data or render-affecting
    /// tilemap metadata through Tilemap2D methods increments this so render
    /// upload code can skip unchanged buffers without scanning tile payloads.
    revision: u64,
    /// The node instances spawned for scene tiles, by cell, see
    /// [`Self::instance_at`]. A clone starts without any.
    scene_tiles: SceneTileInstances<IVec2>,
    #[cfg(any(feature = "physics-2d", feature = "lighting-2d"))]
    collision_dirty: DirtyMarks<TilemapCollisionChunk>,
    /// Local rows whose cells changed, so the renderer rewrites only those
    /// rows of its resident cell grid.
    #[cfg(feature = "render")]
    render_rows: DirtyMarks<u32>,
    /// The history dirty marks describe; a clone starts its own.
    #[cfg(any(feature = "render", feature = "physics-2d", feature = "lighting-2d"))]
    dirty_history: DirtyHistory,
}

impl crate::engine::tilemap2d::Tilemap2DHandles for Tilemap2D {
    fn tileset_handle(&self) -> &Handle<Tileset2D> {
        &self.tileset
    }

    fn set_tileset_handle(&mut self, tileset: Handle<Tileset2D>) {
        self.tileset = tileset;
        self.bump_revision();
        #[cfg(any(feature = "physics-2d", feature = "lighting-2d"))]
        self.collision_dirty.mark_all(self.revision);
    }

    fn tile_data_handle(&self) -> &Handle<TileData2D> {
        &self.tile_data
    }

    fn set_tile_data_handle(&mut self, tile_data: Handle<TileData2D>) {
        self.tile_data = tile_data;
        self.bump_revision();
        #[cfg(any(feature = "physics-2d", feature = "lighting-2d"))]
        self.collision_dirty.mark_all(self.revision);
    }
}

impl Tilemap2D {
    /// Tilemap with `bounds` and every cell empty. The hydration system
    /// replaces the bounds and cells once the referenced [`TileData2D`] asset
    /// loads.
    pub fn empty(
        tileset: Handle<Tileset2D>,
        tile_data: Handle<TileData2D>,
        bounds: RectInt,
        sort_layer: SortLayer,
        sort_order: SortOrder,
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
            stagger_axis: TilemapStaggerAxis::default(),
            stagger_index: TilemapStaggerIndex::default(),
            hex_side_length: 0,
            auto_tile_seed: 0,
            revision: 1,
            scene_tiles: SceneTileInstances::default(),
            #[cfg(any(feature = "physics-2d", feature = "lighting-2d"))]
            collision_dirty: DirtyMarks::all(1),
            #[cfg(feature = "render")]
            render_rows: DirtyMarks::all(1),
            #[cfg(any(feature = "render", feature = "physics-2d", feature = "lighting-2d"))]
            dirty_history: DirtyHistory::new(),
        }
    }

    /// Construct from pre-decoded cells, row-major inside `bounds`. Returns
    /// [`TileDataLenMismatch`] unless there is one cell per bounds cell.
    pub fn with_tiles(
        tileset: Handle<Tileset2D>,
        tile_data: Handle<TileData2D>,
        bounds: RectInt,
        sort_layer: SortLayer,
        sort_order: SortOrder,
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
            stagger_axis: TilemapStaggerAxis::default(),
            stagger_index: TilemapStaggerIndex::default(),
            hex_side_length: 0,
            auto_tile_seed: 0,
            revision: 1,
            scene_tiles: SceneTileInstances::default(),
            #[cfg(any(feature = "physics-2d", feature = "lighting-2d"))]
            collision_dirty: DirtyMarks::all(1),
            #[cfg(feature = "render")]
            render_rows: DirtyMarks::all(1),
            #[cfg(any(feature = "render", feature = "physics-2d", feature = "lighting-2d"))]
            dirty_history: DirtyHistory::new(),
        })
    }

    /// Set the projection mode in-place and return `self` for chaining.
    pub fn with_projection(mut self, projection: TilemapProjection) -> Self {
        self.set_projection(projection);
        self
    }

    pub fn tileset(&self) -> AssetRef<Tileset2D> {
        AssetRef::new(self.tileset.id())
    }

    pub fn tile_data(&self) -> AssetRef<TileData2D> {
        AssetRef::new(self.tile_data.id())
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

    pub fn sort_layer(&self) -> SortLayer {
        self.sort_layer
    }

    pub fn set_sort_layer(&mut self, sort_layer: SortLayer) {
        if self.sort_layer != sort_layer {
            self.sort_layer = sort_layer;
            self.bump_revision();
        }
    }

    pub fn with_sort_layer(mut self, sort_layer: SortLayer) -> Self {
        self.set_sort_layer(sort_layer);
        self
    }

    pub fn sort_order(&self) -> SortOrder {
        self.sort_order
    }

    pub fn set_sort_order(&mut self, sort_order: SortOrder) {
        if self.sort_order != sort_order {
            self.sort_order = sort_order;
            self.bump_revision();
        }
    }

    pub fn with_sort_order(mut self, sort_order: SortOrder) -> Self {
        self.set_sort_order(sort_order);
        self
    }

    pub(crate) fn content_revision(&self) -> u64 {
        self.revision
    }

    /// The root of the node instance spawned for the scene tile at `cell`:
    /// a tile whose [`TileDef2D::scene`](crate::TileDef2D::scene) names a
    /// node asset. `None` when the cell is empty or its tile has no scene,
    /// when the scene has not spawned yet, and when the instance was
    /// destroyed.
    ///
    /// Instances are spawned and removed in `PreRender`: after
    /// [`Self::set_tile`] the cell answers with its new instance from the
    /// next `PreRender` on, or later while the node asset still loads. A
    /// cell keeps its instance while its tile and flips stay the same, and
    /// a destroyed instance is not spawned again until the tile changes.
    pub fn instance_at(&self, cell: Vector2Int) -> Option<Entity> {
        self.scene_tiles.instance_at(cell.to_glam())
    }

    pub(crate) fn scene_tiles(&self) -> &SceneTileInstances<IVec2> {
        &self.scene_tiles
    }

    pub(crate) fn scene_tiles_mut(&mut self) -> &mut SceneTileInstances<IVec2> {
        &mut self.scene_tiles
    }

    pub fn set_projection(&mut self, projection: TilemapProjection) {
        if self.projection != projection {
            self.projection = projection;
            self.layout_changed();
        }
    }

    /// The axis whose lines alternate in a `Staggered` or `Hexagonal`
    /// projection.
    pub fn stagger_axis(&self) -> TilemapStaggerAxis {
        self.stagger_axis
    }

    pub fn set_stagger_axis(&mut self, stagger_axis: TilemapStaggerAxis) {
        if self.stagger_axis != stagger_axis {
            self.stagger_axis = stagger_axis;
            self.layout_changed();
        }
    }

    pub fn with_stagger_axis(mut self, stagger_axis: TilemapStaggerAxis) -> Self {
        self.set_stagger_axis(stagger_axis);
        self
    }

    /// Which lines of a `Staggered` or `Hexagonal` projection shift.
    pub fn stagger_index(&self) -> TilemapStaggerIndex {
        self.stagger_index
    }

    pub fn set_stagger_index(&mut self, stagger_index: TilemapStaggerIndex) {
        if self.stagger_index != stagger_index {
            self.stagger_index = stagger_index;
            self.layout_changed();
        }
    }

    pub fn with_stagger_index(mut self, stagger_index: TilemapStaggerIndex) -> Self {
        self.set_stagger_index(stagger_index);
        self
    }

    /// The length in tileset pixels of a hexagon's flat side, measured
    /// along the stagger axis, as Tiled's `hexsidelength`. Zero draws
    /// diamonds; a length past the tile's extent on that axis counts as that
    /// extent. Only the `Hexagonal` projection reads it.
    pub fn hex_side_length(&self) -> u32 {
        self.hex_side_length
    }

    pub fn set_hex_side_length(&mut self, hex_side_length: u32) {
        if self.hex_side_length != hex_side_length {
            self.hex_side_length = hex_side_length;
            self.layout_changed();
        }
    }

    pub fn with_hex_side_length(mut self, hex_side_length: u32) -> Self {
        self.set_hex_side_length(hex_side_length);
        self
    }

    /// Deterministic seed used to break weighted ties between equal-scoring
    /// auto-tile candidates. Defaults to `0`.
    pub fn auto_tile_seed(&self) -> u64 {
        self.auto_tile_seed
    }

    /// Set the deterministic seed used by [`Self::set_auto_tile`],
    /// [`Self::set_auto_tiles`], [`Self::erase_auto_tile`], and
    /// [`Self::erase_auto_tiles`].
    pub fn set_auto_tile_seed(&mut self, seed: u64) {
        self.auto_tile_seed = seed;
    }

    /// Set [`Self::auto_tile_seed`] in-place and return `self` for chaining.
    pub fn with_auto_tile_seed(mut self, seed: u64) -> Self {
        self.set_auto_tile_seed(seed);
        self
    }

    /// Paint a single cell with `terrain` from auto-tile `set` in `tileset`,
    /// updating the cell and every adjacent neighbor belonging to `set`.
    ///
    /// Existing tint indices on occupied cells are preserved; newly occupied
    /// cells receive tint `0`. On error, zero cells or bounds change.
    pub fn set_auto_tile(
        &mut self,
        cell: Vector2Int,
        set: u32,
        terrain: u32,
        tileset: &Tileset2D,
    ) -> Result<(), AutoTileError> {
        self.set_auto_tiles(&[cell], set, terrain, tileset)
    }

    /// Paint a batch of cells with `terrain` from auto-tile `set` in
    /// `tileset`, updating every painted cell and every adjacent neighbor
    /// belonging to `set` from a single pre-edit snapshot.
    ///
    /// Duplicates count once and input order has no effect. Existing tint
    /// indices on occupied cells are preserved; newly occupied cells receive
    /// tint `0`. On error (including bounds overflow or allocation failure on
    /// any cell in the batch), zero cells or bounds change.
    pub fn set_auto_tiles(
        &mut self,
        cells: &[Vector2Int],
        set: u32,
        terrain: u32,
        tileset: &Tileset2D,
    ) -> Result<(), AutoTileError> {
        let writes = solve_auto_tiles_2d(
            self.grid_kind(),
            tileset,
            self.auto_tile_seed,
            set,
            Some(terrain),
            glam_slice(cells),
            |c| self.get_tile(c.to_script()),
        )?;
        let grown = check_grown_bounds_2d(self.cell_bounds(), glam_slice(cells))?;
        if writes.is_empty() {
            return Ok(());
        }
        self.resize_bounds(grown).map_err(map_bounds_error_2d)?;
        for (cell, tile) in writes {
            self.set_tile(cell.to_script(), tile).map_err(map_bounds_error_2d)?;
        }
        Ok(())
    }

    /// Erase a single cell belonging to auto-tile `set` in `tileset` and
    /// re-solve its remaining neighbors in `set`.
    ///
    /// If `cell` is empty or holds a tile from another set (or no set), it is
    /// left untouched and `Ok(())` is returned.
    pub fn erase_auto_tile(&mut self, cell: Vector2Int, set: u32, tileset: &Tileset2D) -> Result<(), AutoTileError> {
        self.erase_auto_tiles(&[cell], set, tileset)
    }

    /// Erase every cell in `cells` that currently belongs to auto-tile `set`
    /// in `tileset` and re-solve their remaining neighbors in `set`.
    ///
    /// Cells that are empty or hold tiles from another set (or no set) are
    /// left untouched and are not an error. Duplicates count once and input
    /// order has no effect.
    pub fn erase_auto_tiles(
        &mut self,
        cells: &[Vector2Int],
        set: u32,
        tileset: &Tileset2D,
    ) -> Result<(), AutoTileError> {
        let writes = solve_auto_tiles_2d(
            self.grid_kind(),
            tileset,
            self.auto_tile_seed,
            set,
            None,
            glam_slice(cells),
            |c| self.get_tile(c.to_script()),
        )?;
        for (cell, tile) in writes {
            self.set_tile(cell.to_script(), tile).map_err(map_bounds_error_2d)?;
        }
        Ok(())
    }

    /// Tilemap-local centre of `cell`, as the renderer and the colliders
    /// place it. `tileset` is the tilemap's loaded [`Self::tileset`], whose
    /// tile size sizes the cells. `pixels_per_unit` must be positive and is
    /// the world's [`PixelsPerUnit`](acacia_render2d::PixelsPerUnit)
    /// resource, or [`DEFAULT_PIXELS_PER_UNIT`](acacia_render2d::DEFAULT_PIXELS_PER_UNIT)
    /// when the world has none; a script reads it from the world. Orthogonal
    /// tilemaps put cell `(0, 0)`'s min corner at the origin, every other
    /// projection its centre. Pure math: any cell maps, inside the bounds or
    /// not.
    pub fn tile_to_local(&self, cell: Vector2Int, tileset: &Tileset2D, pixels_per_unit: f32) -> Vector2 {
        self.grid(tileset.tile_size, pixels_per_unit)
            .center(cell.to_glam())
            .to_script()
    }

    /// The cell holding the tilemap-local point `local`, with `tileset` and
    /// `pixels_per_unit` as [`Self::tile_to_local`] takes them; a cell's
    /// centre maps back to that cell. Orthogonal cells own their min edges
    /// and isometric diamonds resolve a point on an edge half away from
    /// zero; staggered and hexagonal cells take the cell whose outline holds
    /// the point. Pure math: the cell may lie outside the bounds.
    pub fn local_to_tile(&self, local: Vector2, tileset: &Tileset2D, pixels_per_unit: f32) -> Vector2Int {
        self.grid(tileset.tile_size, pixels_per_unit)
            .cell_at(local.to_glam())
            .to_script()
    }

    /// The cells around `cell`: first the ones sharing an edge with it, then
    /// the ones sharing only a corner, each group counter-clockwise from the
    /// +X direction. Orthogonal, isometric and staggered cells have four of
    /// each; hexagons have six edge neighbours and no others.
    pub fn neighbors(&self, cell: Vector2Int) -> impl Iterator<Item = Vector2Int> + use<> {
        let (cells, count) = self.grid_kind().neighbors(cell.to_glam());
        cells.into_iter().take(count).map(ToScript::to_script)
    }

    /// The cell shape and arrangement of the projection.
    pub(crate) fn grid_kind(&self) -> GridKind {
        let stagger = Stagger {
            axis: self.stagger_axis,
            index: self.stagger_index,
        };
        match self.projection {
            TilemapProjection::Orthogonal => GridKind::Square,
            TilemapProjection::Isometric => GridKind::Isometric,
            TilemapProjection::Staggered => GridKind::Staggered(stagger),
            TilemapProjection::Hexagonal => GridKind::Hexagonal(stagger),
        }
    }

    /// The layout of the cells with tiles `tile_size` pixels big at
    /// `pixels_per_unit`.
    pub(crate) fn grid(&self, tile_size: glam::UVec2, pixels_per_unit: f32) -> GridLayout {
        GridLayout::new(
            self.grid_kind(),
            tile_size.as_vec2() / pixels_per_unit,
            self.hex_side_length as f32 / pixels_per_unit,
        )
    }

    /// Bookkeeping after the projection or stagger moved every cell.
    fn layout_changed(&mut self) {
        self.bump_revision();
        #[cfg(any(feature = "physics-2d", feature = "lighting-2d"))]
        self.collision_dirty.mark_all(self.revision);
    }

    pub fn set_tileset(&mut self, tileset: AssetRef<Tileset2D>) {
        if self.tileset.id() != tileset.id() {
            self.set_tileset_handle(Handle::new(tileset.id()));
        }
    }

    pub fn set_tile_data(&mut self, tile_data: AssetRef<TileData2D>) {
        if self.tile_data.id() != tile_data.id() {
            self.set_tile_data_handle(Handle::new(tile_data.id()));
        }
    }

    /// Select a tile-data asset for an animated tilemap frame. The bounds
    /// and cells are cleared until hydration applies the selected asset,
    /// which carries the frame's own bounds.
    pub(crate) fn set_tile_data_frame(&mut self, tile_data: Handle<TileData2D>) {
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
        self.cell_bounds()
            .index_of(acacia_core::engine::ToScript::to_script(cell))
    }

    /// Tile at `cell`. Cells outside the bounds read as an empty cell.
    pub fn get_tile(&self, cell: Vector2Int) -> TileCell2D {
        self.cells.get_tile(cell)
    }

    pub fn cell_has_navigation(&self, cell: Vector2Int, tileset: &Tileset2D) -> bool {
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
    pub fn set_tile(&mut self, cell: Vector2Int, tile: TileCell2D) -> Result<(), TilemapBoundsError2D> {
        #[cfg(any(feature = "render", feature = "physics-2d", feature = "lighting-2d"))]
        let before = self.cell_bounds();
        if !self.cells.set_tile(cell, tile)? {
            return Ok(());
        }
        #[cfg(any(feature = "render", feature = "physics-2d", feature = "lighting-2d"))]
        if self.cell_bounds() != before {
            self.bounds_changed();
            return Ok(());
        }
        self.bump_revision();
        self.scene_tiles.touch(cell.to_glam());
        #[cfg(any(feature = "render", feature = "physics-2d", feature = "lighting-2d"))]
        let local = (cell.to_glam() - before.min().to_glam()).as_uvec2();
        #[cfg(any(feature = "physics-2d", feature = "lighting-2d"))]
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

    #[cfg(any(feature = "physics-2d", feature = "lighting-2d"))]
    pub(crate) fn collision_invalidation_since(&self, revision: u64) -> DirtyInvalidation<TilemapCollisionChunk> {
        self.collision_dirty.since(revision)
    }

    #[cfg(any(feature = "physics-2d", feature = "lighting-2d"))]
    pub(crate) fn chunk_history(&self) -> u64 {
        self.dirty_history.id()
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
        self.dirty_history.id()
    }

    /// Bookkeeping after the bounds or every cell may have changed.
    fn bounds_changed(&mut self) {
        self.bump_revision();
        self.scene_tiles.touch_all();
        #[cfg(any(feature = "physics-2d", feature = "lighting-2d"))]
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
