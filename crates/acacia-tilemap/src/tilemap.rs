//! `Tilemap2D` runtime component.
//!
//! Per the 2D spec, a `Tilemap2D` references a [`Tileset`] asset, carries a
//! grid size, a flat row-major tile array, and sort metadata. Multiple
//! `Tilemap2D` components on separate entities make up multi-layer scenes
//! (ground, decoration, foreground).
//!
//! `tile_data` is a runtime-only handle that points at the [`TileData`]
//! binary asset whose contents fill the `tiles` array. The descriptor (see
//! `tilemap_serde`) parses the asset reference from the node file; a
//! hydration system attaches the decoded data to the component once the
//! asset is loaded. The handle field is not part of the public spec data
//! shape but mirrors the way `acacia-render2d::SpriteRenderer` carries
//! `Handle<Sprite>` alongside the spec fields.

use acacia_ecs::Component;
use acacia_loader::Handle;
use glam::{IVec2, UVec2, Vec2};

use crate::tile_data::{TileCell, TileData};
use crate::tileset::Tileset;

#[cfg(feature = "physics-2d")]
mod collision_dirty;

#[cfg(all(test, feature = "physics-2d"))]
#[path = "tests/tilemap/collision_tracking_tests/mod.rs"]
mod collision_tracking_tests;

#[cfg(feature = "physics-2d")]
use collision_dirty::TilemapCollisionDirty;
#[cfg(feature = "physics-2d")]
pub(crate) use collision_dirty::TilemapCollisionInvalidation;
#[cfg(feature = "physics-2d")]
pub use collision_dirty::{TilemapCollisionChunk, TILEMAP_COLLISION_CHUNK_SIZE};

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
pub enum Projection {
    #[default]
    Orthogonal,
    Isometric,
}

impl Projection {
    /// Tilemap-local world position of `cell`'s centre.
    ///
    /// Orthogonal: the tilemap origin is cell `(0, 0)`'s *min corner*, so the
    /// centre is `(cell + 0.5) * tile_world_size`. Isometric: the origin is
    /// cell `(0, 0)`'s *centre* and the grid maps through
    /// [`iso_grid_to_local`]. Pure math — `cell` may lie outside the grid.
    pub fn cell_centre_local(self, cell: IVec2, tile_world_size: Vec2) -> Vec2 {
        let g = Vec2::new(cell.x as f32, cell.y as f32);
        match self {
            Projection::Orthogonal => (g + Vec2::splat(0.5)) * tile_world_size,
            Projection::Isometric => iso_grid_to_local(g, tile_world_size),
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
            Projection::Orthogonal => (local / tile_world_size).floor(),
            Projection::Isometric => iso_local_to_grid(local, tile_world_size).round(),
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

/// Result of attempting to mutate a tile out of bounds via [`Tilemap2D::set_tile`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutOfBounds {
    pub x: u32,
    pub y: u32,
    pub size: UVec2,
}

impl std::fmt::Display for OutOfBounds {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "tile coordinate ({}, {}) is outside tilemap of size ({}, {})",
            self.x, self.y, self.size.x, self.size.y
        )
    }
}

impl std::error::Error for OutOfBounds {}

/// Result of attempting to apply a [`TileData`] payload whose length doesn't
/// match the tilemap's grid size.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileDataLenMismatch {
    pub expected: usize,
    pub actual: usize,
}

impl std::fmt::Display for TileDataLenMismatch {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "tile data length {} does not match tilemap grid size {}",
            self.actual, self.expected
        )
    }
}

impl std::error::Error for TileDataLenMismatch {}

/// Tilemap2D layer component. One entity per visual layer.
#[derive(Debug, Clone, Component)]
pub struct Tilemap2D {
    tileset: Handle<Tileset>,
    /// Handle to the binary tile grid asset. Until hydration, `tiles` may be
    /// an empty placeholder of length `size.x * size.y`.
    tile_data: Handle<TileData>,
    size: UVec2,
    /// Row-major tile grid. `tiles[y * size.x + x]` is the tile at `(x, y)`.
    tiles: Vec<TileCell>,
    pub sort_layer: u8,
    pub sort_order: i16,
    /// World-space projection mode (orthogonal grid vs. isometric diamond).
    /// Programmatic constructors initialize it to `Orthogonal`.
    projection: Projection,
    /// Runtime content revision. Mutating tile data or render-affecting
    /// tilemap metadata through Tilemap2D methods increments this so render
    /// upload code can skip unchanged buffers without scanning tile payloads.
    revision: u64,
    #[cfg(feature = "physics-2d")]
    collision_dirty: TilemapCollisionDirty,
}

impl Tilemap2D {
    /// Empty placeholder tilemap. All cells start as [`TileCell::EMPTY`]; the hydration
    /// system fills them in once the referenced [`TileData`] asset loads.
    /// Allocates a zero-sized buffer when `size.x * size.y` overflows a
    /// `usize`; the spec mandates `size = (0, 0)` issues zero draw calls and
    /// uploads an empty buffer, so saturating to zero matches that behaviour.
    pub fn empty(
        tileset: Handle<Tileset>,
        tile_data: Handle<TileData>,
        size: UVec2,
        sort_layer: u8,
        sort_order: i16,
    ) -> Self {
        let cell_count = cell_count(size);
        Self {
            tileset,
            tile_data,
            size,
            tiles: vec![TileCell::EMPTY; cell_count],
            sort_layer,
            sort_order,
            projection: Projection::Orthogonal,
            revision: 1,
            #[cfg(feature = "physics-2d")]
            collision_dirty: TilemapCollisionDirty::all(1),
        }
    }

    /// Construct from a pre-decoded tile array. Returns
    /// [`TileDataLenMismatch`] if `tiles.len() != size.x * size.y`.
    pub fn with_tiles(
        tileset: Handle<Tileset>,
        tile_data: Handle<TileData>,
        size: UVec2,
        sort_layer: u8,
        sort_order: i16,
        tiles: Vec<TileCell>,
    ) -> Result<Self, TileDataLenMismatch> {
        let expected = cell_count(size);
        if tiles.len() != expected {
            return Err(TileDataLenMismatch {
                expected,
                actual: tiles.len(),
            });
        }
        Ok(Self {
            tileset,
            tile_data,
            size,
            tiles,
            sort_layer,
            sort_order,
            projection: Projection::Orthogonal,
            revision: 1,
            #[cfg(feature = "physics-2d")]
            collision_dirty: TilemapCollisionDirty::all(1),
        })
    }

    /// Set the projection mode in-place and return `self` for chaining.
    pub fn with_projection(mut self, projection: Projection) -> Self {
        self.set_projection(projection);
        self
    }

    pub fn tileset(&self) -> &Handle<Tileset> {
        &self.tileset
    }

    pub fn tile_data(&self) -> &Handle<TileData> {
        &self.tile_data
    }

    pub fn size(&self) -> UVec2 {
        self.size
    }

    pub fn tiles(&self) -> &[TileCell] {
        &self.tiles
    }

    pub fn projection(&self) -> Projection {
        self.projection
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn set_projection(&mut self, projection: Projection) {
        if self.projection != projection {
            self.projection = projection;
            self.bump_revision();
            #[cfg(feature = "physics-2d")]
            self.collision_dirty.mark_all(self.revision);
        }
    }

    pub fn set_tileset(&mut self, tileset: Handle<Tileset>) {
        self.tileset = tileset;
        self.bump_revision();
        #[cfg(feature = "physics-2d")]
        self.collision_dirty.mark_all(self.revision);
    }

    pub fn set_tile_data(&mut self, tile_data: Handle<TileData>) {
        self.tile_data = tile_data;
        self.bump_revision();
        #[cfg(feature = "physics-2d")]
        self.collision_dirty.mark_all(self.revision);
    }

    /// Select a tile-data asset with its exact grid dimensions. Used by
    /// animated tilemaps whose frame dimensions may differ. The grid is
    /// cleared until hydration applies the selected asset.
    pub fn set_tile_data_frame(&mut self, tile_data: Handle<TileData>, size: UVec2) {
        if self.tile_data.id() == tile_data.id() && self.size == size {
            return;
        }
        self.tile_data = tile_data;
        self.size = size;
        self.tiles = vec![TileCell::EMPTY; cell_count(size)];
        self.bump_revision();
        #[cfg(feature = "physics-2d")]
        self.collision_dirty.mark_all(self.revision);
    }

    pub fn replace_grid(
        &mut self,
        size: UVec2,
        tiles: Vec<TileCell>,
    ) -> Result<(), TileDataLenMismatch> {
        let expected = cell_count(size);
        if tiles.len() != expected {
            return Err(TileDataLenMismatch {
                expected,
                actual: tiles.len(),
            });
        }
        if self.size != size || self.tiles != tiles {
            self.size = size;
            self.tiles = tiles;
            self.bump_revision();
            #[cfg(feature = "physics-2d")]
            self.collision_dirty.mark_all(self.revision);
        }
        Ok(())
    }

    /// Total cell count (`size.x * size.y`), saturating on overflow.
    pub fn cell_count(&self) -> usize {
        cell_count(self.size)
    }

    /// True when the tilemap covers zero cells. Spec-mandated `size = (0, 0)`
    /// case where the render pass must upload an empty buffer.
    pub fn is_empty(&self) -> bool {
        self.size.x == 0 || self.size.y == 0
    }

    /// Linear index of `(x, y)`, or `None` if out of bounds.
    pub fn linear_index(&self, x: u32, y: u32) -> Option<usize> {
        if x >= self.size.x || y >= self.size.y {
            return None;
        }
        Some(y as usize * self.size.x as usize + x as usize)
    }

    /// Tile at `(x, y)`. Out-of-bounds coordinates read as an empty cell;
    /// callers use [`Self::linear_index`] when the distinction matters.
    pub fn get_tile(&self, x: u32, y: u32) -> TileCell {
        self.linear_index(x, y)
            .map_or(TileCell::EMPTY, |i| self.tiles[i])
    }

    /// Set the tile at `(x, y)`. Returns [`OutOfBounds`] for out-of-range
    /// coordinates.
    pub fn set_tile(&mut self, x: u32, y: u32, tile: TileCell) -> Result<(), OutOfBounds> {
        let i = self.linear_index(x, y).ok_or(OutOfBounds {
            x,
            y,
            size: self.size,
        })?;
        if self.tiles[i] != tile {
            self.tiles[i] = tile;
            self.bump_revision();
            #[cfg(feature = "physics-2d")]
            self.collision_dirty.mark_tile(x, y, self.revision);
        }
        Ok(())
    }

    /// Set the tile at `(x, y)`. Silently no-ops for out-of-range coordinates.
    /// Spec lists "silently clamps" as an acceptable failure mode; this is
    /// the no-op variant when callers want it explicit.
    pub fn set_tile_clamped(&mut self, x: u32, y: u32, tile: TileCell) {
        if let Some(i) = self.linear_index(x, y) {
            if self.tiles[i] == tile {
                return;
            }
            self.tiles[i] = tile;
            self.bump_revision();
            #[cfg(feature = "physics-2d")]
            self.collision_dirty.mark_tile(x, y, self.revision);
        }
    }

    /// Replace the tile grid from a freshly loaded [`TileData`] payload.
    /// Returns [`TileDataLenMismatch`] if the payload length doesn't match
    /// the tilemap's `size`.
    pub fn apply_tile_data(&mut self, data: &TileData) -> Result<(), TileDataLenMismatch> {
        let expected = self.cell_count();
        if data.tiles.len() != expected {
            return Err(TileDataLenMismatch {
                expected,
                actual: data.tiles.len(),
            });
        }
        if self.tiles != data.tiles {
            self.tiles.clone_from(&data.tiles);
            self.bump_revision();
            #[cfg(feature = "physics-2d")]
            self.collision_dirty.mark_all(self.revision);
        }
        Ok(())
    }

    #[cfg(feature = "physics-2d")]
    pub(crate) fn collision_invalidation_since(
        &self,
        revision: u64,
    ) -> TilemapCollisionInvalidation {
        self.collision_dirty.since(revision)
    }

    fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1).max(1);
    }
}

fn cell_count(size: UVec2) -> usize {
    (size.x as usize).saturating_mul(size.y as usize)
}

#[cfg(test)]
#[path = "tests/tilemap/mod.rs"]
mod tests;

impl acacia_ecs::EnableableComponent for Tilemap2D {}
