//! The `Tilemap3D` component.

use acacia_core::AssetId;
use acacia_ecs::Component;
use acacia_loader::Handle;
use glam::{IVec3, Vec3};

use super::cells::{TileCell3D, TileData3D, TilemapBoundsError3D};
use super::tileset::Tileset3D;
use crate::bounds_int::BoundsInt;

/// A cell size or tile anchor a [`Tilemap3D`] cannot take.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Tilemap3DSettingError {
    /// Every cell size component must be finite and above zero.
    CellSize(Vec3),
    /// Every tile anchor component must be finite.
    TileAnchor(Vec3),
}

impl std::fmt::Display for Tilemap3DSettingError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::CellSize(size) => {
                write!(f, "cell size {size} must be finite and above zero")
            }
            Self::TileAnchor(anchor) => write!(f, "tile anchor {anchor} must be finite"),
        }
    }
}

impl std::error::Error for Tilemap3DSettingError {}

impl Tilemap3DSettingError {
    /// Refuse a cell size that is not finite or not above zero.
    pub(crate) fn check_cell_size(cell_size: Vec3) -> Result<(), Self> {
        if !cell_size.is_finite() || cell_size.cmple(Vec3::ZERO).any() {
            return Err(Self::CellSize(cell_size));
        }
        Ok(())
    }

    /// Refuse a tile anchor that is not finite.
    pub(crate) fn check_tile_anchor(tile_anchor: Vec3) -> Result<(), Self> {
        if !tile_anchor.is_finite() {
            return Err(Self::TileAnchor(tile_anchor));
        }
        Ok(())
    }
}

/// A sparse 3D grid of mesh tiles. Each cell holds a tile id and one of the
/// 24 [`CellOrientation`](super::CellOrientation)s.
///
/// The cells live in a [`TileData3D`]: setting a tile outside
/// [`Self::cell_bounds`] grows them, and every cell outside reads as empty.
/// A tile part lands at `T((cell + tile_anchor) * cell_size) *
/// R(orientation) * part_transform` in tilemap-local space.
///
/// [`Self::tileset`] names the tiles the cell ids refer to, and
/// [`Self::tile_data`] the asset the cells load from; see
/// [`hydrate_tilemap3d_cells_system`](super::hydrate_tilemap3d_cells_system).
#[derive(Debug, Clone, Component)]
#[component(enableable)]
pub struct Tilemap3D {
    tileset: Handle<Tileset3D>,
    tile_data: Handle<TileData3D>,
    cells: TileData3D,
    cell_size: Vec3,
    tile_anchor: Vec3,
    cast_shadows: bool,
}

impl Default for Tilemap3D {
    fn default() -> Self {
        Self::new()
    }
}

impl Tilemap3D {
    /// No tileset, no tile data, no cells, cells of size one, tiles anchored
    /// at the cell centre, and shadows on.
    pub fn new() -> Self {
        Self {
            tileset: Handle::new(AssetId::NIL),
            tile_data: Handle::new(AssetId::NIL),
            cells: TileData3D::new(),
            cell_size: Vec3::ONE,
            tile_anchor: Vec3::splat(0.5),
            cast_shadows: true,
        }
    }

    pub fn tileset(&self) -> &Handle<Tileset3D> {
        &self.tileset
    }

    /// Use another tileset; every cell redraws with its tiles.
    pub fn set_tileset(&mut self, tileset: Handle<Tileset3D>) {
        self.tileset = tileset;
        self.cells.touch_all();
    }

    /// The asset the cells load from. The cells are this tilemap's own once
    /// loaded: edits change them, not the asset.
    pub fn tile_data(&self) -> &Handle<TileData3D> {
        &self.tile_data
    }

    /// Load the cells from another asset once it is ready; until then the
    /// current cells stay.
    pub fn set_tile_data(&mut self, tile_data: Handle<TileData3D>) {
        self.tile_data = tile_data;
    }

    /// Replace the bounds and cells with `data`'s, as hydration does.
    pub fn apply_tile_data(&mut self, data: &TileData3D) {
        self.cells.replace_with(data);
    }

    /// The cells, for readers that walk them chunk by chunk.
    pub fn cells(&self) -> &TileData3D {
        &self.cells
    }

    /// Bumped by every change to the cells or to a setting that moves them;
    /// see [`TileData3D::revision`].
    pub fn revision(&self) -> u64 {
        self.cells.revision()
    }

    pub fn cell_size(&self) -> Vec3 {
        self.cell_size
    }

    pub fn set_cell_size(&mut self, cell_size: Vec3) -> Result<(), Tilemap3DSettingError> {
        Tilemap3DSettingError::check_cell_size(cell_size)?;
        if cell_size != self.cell_size {
            self.cell_size = cell_size;
            self.cells.touch_all();
        }
        Ok(())
    }

    /// Where a tile sits in its cell, as a fraction of the cell size.
    pub fn tile_anchor(&self) -> Vec3 {
        self.tile_anchor
    }

    pub fn set_tile_anchor(&mut self, tile_anchor: Vec3) -> Result<(), Tilemap3DSettingError> {
        Tilemap3DSettingError::check_tile_anchor(tile_anchor)?;
        if tile_anchor != self.tile_anchor {
            self.tile_anchor = tile_anchor;
            self.cells.touch_all();
        }
        Ok(())
    }

    pub fn cast_shadows(&self) -> bool {
        self.cast_shadows
    }

    pub fn set_cast_shadows(&mut self, cast_shadows: bool) {
        if cast_shadows != self.cast_shadows {
            self.cast_shadows = cast_shadows;
            self.cells.touch_all();
        }
    }

    pub fn cell_bounds(&self) -> BoundsInt {
        self.cells.cell_bounds()
    }

    pub fn used_cell_count(&self) -> usize {
        self.cells.used_cell_count()
    }

    pub fn used_cells(&self) -> impl Iterator<Item = (IVec3, TileCell3D)> + '_ {
        self.cells.used_cells()
    }

    pub fn used_cells_by_tile(&self, tile_id: u32) -> impl Iterator<Item = IVec3> + '_ {
        self.cells.used_cells_by_tile(tile_id)
    }

    pub fn get_tile(&self, cell: IVec3) -> TileCell3D {
        self.cells.get_tile(cell)
    }

    /// See [`TileData3D::set_tile`].
    pub fn set_tile(
        &mut self,
        cell: IVec3,
        tile: TileCell3D,
    ) -> Result<bool, TilemapBoundsError3D> {
        self.cells.set_tile(cell, tile)
    }

    /// See [`TileData3D::box_fill`].
    pub fn box_fill(
        &mut self,
        area: BoundsInt,
        tile: TileCell3D,
    ) -> Result<bool, TilemapBoundsError3D> {
        self.cells.box_fill(area, tile)
    }

    pub fn clear_all_cells(&mut self) -> bool {
        self.cells.clear_all_cells()
    }

    /// See [`TileData3D::resize_bounds`].
    pub fn resize_bounds(&mut self, bounds: BoundsInt) -> bool {
        self.cells.resize_bounds(bounds)
    }

    /// See [`TileData3D::compress_bounds`].
    pub fn compress_bounds(&mut self) -> bool {
        self.cells.compress_bounds()
    }
}
