//! The `Tilemap3D` component.

use crate::engine::Tilemap3DHandles;
use acacia_core::AssetRef;
use acacia_core::engine::{ToGlam, ToScript, glam_slice};
use acacia_core::{AssetId, BoundsInt, Entity, Vector3, Vector3Int};
use acacia_ecs::Component;
use acacia_loader::Handle;
use glam::{IVec3, Vec3};

use super::auto_tile::{check_grown_bounds_3d, map_bounds_error_3d, solve_auto_tiles_3d};
use super::cells::{TileCell3D, TileData3D, TilemapBoundsError3D};
use super::tileset::Tileset3D;
use acacia_tilemap_core::engine::SceneTileInstances;
use acacia_tilemap_core::{AutoTileError, TilemapStaggerAxis, TilemapStaggerIndex};

/// A cell size, tile anchor or hex side length a [`Tilemap3D`] cannot take.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
pub enum Tilemap3DSettingError {
    /// Every cell size component must be finite and above zero.
    #[error("cell size {0} must be finite and above zero")]
    CellSize(Vector3),
    /// Every tile anchor component must be finite.
    #[error("tile anchor {0} must be finite")]
    TileAnchor(Vector3),
    /// The hex side length must be finite and not below zero.
    #[error("hex side length {0} must be finite and not below zero")]
    HexSideLength(f32),
}

/// How a [`Tilemap3D`] lays its cells out in the horizontal X-Z plane.
/// Layers stack along Y in every layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TilemapCellLayout {
    /// Boxes: cell `c` covers `[c, c + 1) * cell_size`.
    #[default]
    Square,
    /// Hexagonal prisms in offset coordinates: the cell's `x` and `z` pick
    /// its column and row like a hexagonal `Tilemap2D`'s cell, with rows
    /// along +Z, and every other line shifted half a cell.
    Hexagonal,
}

impl Tilemap3DSettingError {
    /// Refuse a cell size that is not finite or not above zero.
    pub fn check_cell_size(cell_size: Vector3) -> Result<(), Self> {
        if !cell_size.is_finite() || cell_size.to_glam().cmple(Vec3::ZERO).any() {
            return Err(Self::CellSize(cell_size));
        }
        Ok(())
    }

    /// Refuse a tile anchor that is not finite.
    pub fn check_tile_anchor(tile_anchor: Vector3) -> Result<(), Self> {
        if !tile_anchor.is_finite() {
            return Err(Self::TileAnchor(tile_anchor));
        }
        Ok(())
    }

    /// Refuse a hex side length that is not finite or below zero.
    pub(crate) fn check_hex_side_length(hex_side_length: f32) -> Result<(), Self> {
        if !hex_side_length.is_finite() || hex_side_length < 0.0 {
            return Err(Self::HexSideLength(hex_side_length));
        }
        Ok(())
    }
}

/// A sparse 3D grid of mesh tiles. Each cell holds a tile id and one of the
/// 24 [`CellOrientation`](super::CellOrientation)s.
///
/// The cells live in a [`TileData3D`]: setting a tile outside
/// [`Self::cell_bounds`] grows them, and every cell outside reads as empty.
/// A tile part lands at `part_transform * tile_placement` in tilemap-local
/// space; see [`Self::tile_placement`].
///
/// [`Self::tileset`] names the tiles the cell ids refer to, and
/// [`Self::tile_data`] the asset the cells load from; see
/// [`hydrate_tilemap_3d_cells_system`](super::hydrate_tilemap_3d_cells_system).
#[derive(Debug, Clone, Component)]
#[component(enableable)]
pub struct Tilemap3D {
    tileset: Handle<Tileset3D>,
    tile_data: Handle<TileData3D>,
    cells: TileData3D,
    cell_size: Vector3,
    tile_anchor: Vector3,
    shadow_casting_mode: acacia_core::ShadowCastingMode,
    receive_shadows: bool,
    cell_layout: TilemapCellLayout,
    stagger_axis: TilemapStaggerAxis,
    stagger_index: TilemapStaggerIndex,
    hex_side_length: f32,
    auto_tile_seed: u64,
    /// The node instances of scene tiles; a clone starts without any.
    scene_tiles: SceneTileInstances<IVec3>,
}

impl Default for Tilemap3D {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::engine::Tilemap3DHandles for Tilemap3D {
    fn tileset_handle(&self) -> &Handle<Tileset3D> {
        &self.tileset
    }

    fn set_tileset_handle(&mut self, tileset: Handle<Tileset3D>) {
        self.tileset = tileset;
        self.cells.touch_all();
    }

    fn tile_data_handle(&self) -> &Handle<TileData3D> {
        &self.tile_data
    }

    fn set_tile_data_handle(&mut self, tile_data: Handle<TileData3D>) {
        self.tile_data = tile_data;
    }
}

impl Tilemap3D {
    /// No tileset, no tile data, no cells, square cells of size one, tiles
    /// anchored at the cell centre, and shadows on.
    pub fn new() -> Self {
        Self {
            tileset: Handle::new(AssetId::NIL),
            tile_data: Handle::new(AssetId::NIL),
            cells: TileData3D::new(),
            cell_size: Vector3::ONE,
            tile_anchor: Vector3::splat(0.5),
            shadow_casting_mode: acacia_core::ShadowCastingMode::On,
            receive_shadows: true,
            cell_layout: TilemapCellLayout::Square,
            stagger_axis: TilemapStaggerAxis::default(),
            stagger_index: TilemapStaggerIndex::default(),
            hex_side_length: 0.0,
            auto_tile_seed: 0,
            scene_tiles: SceneTileInstances::default(),
        }
    }

    pub fn tileset(&self) -> AssetRef<Tileset3D> {
        AssetRef::new(self.tileset.id())
    }

    /// Use another tileset; every cell redraws with its tiles.
    pub fn set_tileset(&mut self, tileset: AssetRef<Tileset3D>) {
        if self.tileset.id() != tileset.id() {
            self.set_tileset_handle(Handle::new(tileset.id()));
        }
    }

    /// The asset the cells load from. The cells are this tilemap's own once
    /// loaded: edits change them, not the asset.
    pub fn tile_data(&self) -> AssetRef<TileData3D> {
        AssetRef::new(self.tile_data.id())
    }

    /// Load the cells from another asset once it is ready; until then the
    /// current cells stay.
    pub fn set_tile_data(&mut self, tile_data: AssetRef<TileData3D>) {
        if self.tile_data.id() != tile_data.id() {
            self.set_tile_data_handle(Handle::new(tile_data.id()));
        }
    }

    /// Replace the bounds and cells with `data`'s, as hydration does.
    pub(crate) fn replace_tile_data(&mut self, data: &TileData3D) {
        self.cells.replace_with(data);
        self.scene_tiles.touch_all();
    }

    /// The cells, for readers that walk them chunk by chunk.
    pub fn cells(&self) -> &TileData3D {
        &self.cells
    }

    /// Bumped by every change to the cells or to a setting that moves them;
    /// see [`TileData3D::revision`].
    pub(crate) fn content_revision(&self) -> u64 {
        self.cells.content_revision()
    }

    pub fn cell_size(&self) -> Vector3 {
        self.cell_size
    }

    pub fn set_cell_size(&mut self, cell_size: Vector3) -> Result<(), Tilemap3DSettingError> {
        Tilemap3DSettingError::check_cell_size(cell_size)?;
        if cell_size != self.cell_size {
            self.cell_size = cell_size;
            self.cells.touch_all();
        }
        Ok(())
    }

    /// Where a tile sits in its cell, as a fraction of the cell size.
    pub fn tile_anchor(&self) -> Vector3 {
        self.tile_anchor
    }

    pub fn set_tile_anchor(&mut self, tile_anchor: Vector3) -> Result<(), Tilemap3DSettingError> {
        Tilemap3DSettingError::check_tile_anchor(tile_anchor)?;
        if tile_anchor != self.tile_anchor {
            self.tile_anchor = tile_anchor;
            self.cells.touch_all();
        }
        Ok(())
    }

    /// How tiles cast shadows, combined with each tile's own
    /// [`ShadowCastingMode`](acacia_core::ShadowCastingMode): if either the
    /// map or the tile is `Off`, the tile casts nothing; else the map's mode
    /// counts if it is not `On`; else the tile's.
    pub fn shadow_casting_mode(&self) -> acacia_core::ShadowCastingMode {
        self.shadow_casting_mode
    }

    pub fn set_shadow_casting_mode(&mut self, shadow_casting_mode: acacia_core::ShadowCastingMode) {
        if shadow_casting_mode != self.shadow_casting_mode {
            self.shadow_casting_mode = shadow_casting_mode;
            self.cells.touch_all();
        }
    }

    /// Whether the tilemap receives shadows from shadow maps and screen-space
    /// contact shadows. Cloud shadows, lightmaps, probes, and ambient light
    /// are unaffected.
    pub fn receive_shadows(&self) -> bool {
        self.receive_shadows
    }

    pub fn set_receive_shadows(&mut self, receive_shadows: bool) {
        if receive_shadows != self.receive_shadows {
            self.receive_shadows = receive_shadows;
            self.cells.touch_all();
        }
    }

    /// How the cells sit in the horizontal plane.
    pub fn cell_layout(&self) -> TilemapCellLayout {
        self.cell_layout
    }

    pub fn set_cell_layout(&mut self, cell_layout: TilemapCellLayout) {
        if cell_layout != self.cell_layout {
            self.cell_layout = cell_layout;
            self.cells.touch_all();
        }
    }

    /// The axis whose lines alternate in the `Hexagonal` layout. The
    /// horizontal plane is X by Z, so `Y` names the Z axis: rows of equal z
    /// alternate, as a `Tilemap2D`'s rows do.
    pub fn stagger_axis(&self) -> TilemapStaggerAxis {
        self.stagger_axis
    }

    pub fn set_stagger_axis(&mut self, stagger_axis: TilemapStaggerAxis) {
        if stagger_axis != self.stagger_axis {
            self.stagger_axis = stagger_axis;
            self.cells.touch_all();
        }
    }

    /// Which lines of the `Hexagonal` layout shift.
    pub fn stagger_index(&self) -> TilemapStaggerIndex {
        self.stagger_index
    }

    pub fn set_stagger_index(&mut self, stagger_index: TilemapStaggerIndex) {
        if stagger_index != self.stagger_index {
            self.stagger_index = stagger_index;
            self.cells.touch_all();
        }
    }

    /// The length in local units of a hexagon's flat side along the stagger
    /// axis. Zero makes diamonds; a length past the cell size on that axis
    /// counts as that size. Only the `Hexagonal` layout reads it.
    pub fn hex_side_length(&self) -> f32 {
        self.hex_side_length
    }

    pub fn set_hex_side_length(&mut self, hex_side_length: f32) -> Result<(), Tilemap3DSettingError> {
        Tilemap3DSettingError::check_hex_side_length(hex_side_length)?;
        if hex_side_length != self.hex_side_length {
            self.hex_side_length = hex_side_length;
            self.cells.touch_all();
        }
        Ok(())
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
    /// updating the cell and every adjacent neighbor (horizontal plus above
    /// and below) belonging to `set`.
    ///
    /// On error, zero cells or bounds change.
    pub fn set_auto_tile(
        &mut self,
        cell: Vector3Int,
        set: u32,
        terrain: u32,
        tileset: &Tileset3D,
    ) -> Result<(), AutoTileError> {
        self.set_auto_tiles(&[cell], set, terrain, tileset)
    }

    /// Paint a batch of cells with `terrain` from auto-tile `set` in
    /// `tileset`, updating every painted cell and every adjacent neighbor
    /// belonging to `set` from a single pre-edit snapshot.
    ///
    /// Duplicates count once and input order has no effect. On error
    /// (including bounds overflow or allocation failure on any cell in the
    /// batch), zero cells or bounds change.
    pub fn set_auto_tiles(
        &mut self,
        cells: &[Vector3Int],
        set: u32,
        terrain: u32,
        tileset: &Tileset3D,
    ) -> Result<(), AutoTileError> {
        let writes = solve_auto_tiles_3d(
            self.cell_layout,
            self.stagger(),
            tileset,
            self.auto_tile_seed,
            set,
            Some(terrain),
            glam_slice(cells),
            |c| self.get_tile(c.to_script()),
        )?;
        let _ = check_grown_bounds_3d(self.cell_bounds(), glam_slice(cells))?;
        if !writes.is_empty() {
            self.cells.apply_batch(&writes).map_err(map_bounds_error_3d)?;
            for &(cell, _) in &writes {
                self.scene_tiles.touch(cell);
            }
        }
        Ok(())
    }

    /// Erase a single cell belonging to auto-tile `set` in `tileset` and
    /// re-solve its remaining neighbors in `set`.
    ///
    /// If `cell` is empty or holds a tile from another set (or no set), it is
    /// left untouched and `Ok(())` is returned.
    pub fn erase_auto_tile(&mut self, cell: Vector3Int, set: u32, tileset: &Tileset3D) -> Result<(), AutoTileError> {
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
        cells: &[Vector3Int],
        set: u32,
        tileset: &Tileset3D,
    ) -> Result<(), AutoTileError> {
        let writes = solve_auto_tiles_3d(
            self.cell_layout,
            self.stagger(),
            tileset,
            self.auto_tile_seed,
            set,
            None,
            glam_slice(cells),
            |c| self.get_tile(c.to_script()),
        )?;
        if !writes.is_empty() {
            self.cells.apply_batch(&writes).map_err(map_bounds_error_3d)?;
            for &(cell, _) in &writes {
                self.scene_tiles.touch(cell);
            }
        }
        Ok(())
    }

    pub fn cell_bounds(&self) -> BoundsInt {
        self.cells.cell_bounds()
    }

    pub fn used_cell_count(&self) -> usize {
        self.cells.used_cell_count()
    }

    pub fn get_used_cells(&self) -> impl Iterator<Item = (Vector3Int, TileCell3D)> + '_ {
        self.cells.get_used_cells()
    }

    pub fn get_used_cells_by_tile(&self, tile_id: u32) -> impl Iterator<Item = Vector3Int> + '_ {
        self.cells.used_cells_by_tile(tile_id)
    }

    pub fn get_tile(&self, cell: Vector3Int) -> TileCell3D {
        self.cells.get_tile(cell)
    }

    /// The root of the node instance spawned for the scene tile at `cell`:
    /// a tile whose [`TileDef3D::scene`](super::TileDef3D::scene) names a
    /// node asset. `None` when the cell is empty or its tile has no scene,
    /// when the scene has not spawned yet, and when the instance was
    /// destroyed.
    ///
    /// Instances are spawned and removed in `PreRender`: after
    /// [`Self::set_tile`] the cell answers with its new instance from the
    /// next `PreRender` on, or later while the node asset still loads. A
    /// cell keeps its instance while its tile and orientation stay the
    /// same, and a destroyed instance is not spawned again until the tile
    /// changes.
    pub fn instance_at(&self, cell: Vector3Int) -> Option<Entity> {
        self.scene_tiles.instance_at(cell.to_glam())
    }

    pub(crate) fn scene_tiles(&self) -> &SceneTileInstances<IVec3> {
        &self.scene_tiles
    }

    pub(crate) fn scene_tiles_mut(&mut self) -> &mut SceneTileInstances<IVec3> {
        &mut self.scene_tiles
    }

    /// See [`TileData3D::set_tile`].
    pub fn set_tile(&mut self, cell: Vector3Int, tile: TileCell3D) -> Result<bool, TilemapBoundsError3D> {
        let changed = self.cells.set_tile(cell, tile)?;
        self.scene_tiles.touch(cell.to_glam());
        Ok(changed)
    }

    /// See [`TileData3D::box_fill`].
    pub fn box_fill(&mut self, area: BoundsInt, tile: TileCell3D) -> Result<bool, TilemapBoundsError3D> {
        let changed = self.cells.box_fill(area, tile)?;
        self.scene_tiles.touch_all();
        Ok(changed)
    }

    pub fn clear_all_cells(&mut self) -> bool {
        self.scene_tiles.touch_all();
        self.cells.clear_cells()
    }

    /// See [`TileData3D::resize_bounds`].
    pub fn resize_bounds(&mut self, bounds: BoundsInt) -> bool {
        self.scene_tiles.touch_all();
        self.cells.resize_bounds(bounds)
    }

    /// See [`TileData3D::compress_bounds`].
    pub fn compress_bounds(&mut self) -> bool {
        self.cells.compress_bounds()
    }
}
