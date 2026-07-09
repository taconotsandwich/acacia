//! `Tilemap` runtime component.
//!
//! Per the 2D spec, a `Tilemap` references a [`Tileset`] asset, carries a
//! grid size, a flat row-major tile array, and sort metadata. Multiple
//! `Tilemap` components on separate entities make up multi-layer scenes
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

use crate::tile_data::TileData;
use crate::tileset::Tileset;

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

/// Result of attempting to mutate a tile out of bounds via [`Tilemap::set_tile`].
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

/// Tilemap layer component. One entity per visual layer.
#[derive(Debug, Clone, Component)]
pub struct Tilemap {
    pub tileset: Handle<Tileset>,
    /// Handle to the binary tile grid asset. Until hydration, `tiles` may be
    /// an empty placeholder of length `size.x * size.y` filled with `None`.
    pub tile_data: Handle<TileData>,
    pub size: UVec2,
    /// Row-major tile grid. `tiles[y * size.x + x]` is the tile at `(x, y)`.
    /// `None` is an empty cell.
    pub tiles: Vec<Option<u16>>,
    pub sort_layer: u8,
    pub sort_order: i16,
    /// World-space projection mode (orthogonal grid vs. isometric diamond).
    /// Defaults to `Orthogonal` for backwards compatibility.
    pub projection: Projection,
    /// Runtime content revision. Mutating tile data or render-affecting
    /// tilemap metadata through Tilemap methods increments this so render
    /// upload code can skip unchanged buffers without scanning tile payloads.
    pub revision: u64,
}

impl Tilemap {
    /// Empty placeholder tilemap. All cells start as `None`; the hydration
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
            tiles: vec![None; cell_count],
            sort_layer,
            sort_order,
            projection: Projection::Orthogonal,
            revision: 1,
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
        tiles: Vec<Option<u16>>,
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
        })
    }

    /// Set the projection mode in-place. Returns `self` so it can chain off
    /// the constructors above without breaking their existing signatures.
    pub fn with_projection(mut self, projection: Projection) -> Self {
        if self.projection != projection {
            self.projection = projection;
            self.bump_revision();
        }
        self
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

    /// Tile at `(x, y)`. Returns `None` both for empty cells and for
    /// out-of-bounds coordinates — the caller bounds-checks via
    /// [`Self::linear_index`] when the distinction matters.
    pub fn get_tile(&self, x: u32, y: u32) -> Option<u16> {
        self.linear_index(x, y).and_then(|i| self.tiles[i])
    }

    /// Set the tile at `(x, y)`. Returns [`OutOfBounds`] for out-of-range
    /// coordinates.
    pub fn set_tile(&mut self, x: u32, y: u32, tile: Option<u16>) -> Result<(), OutOfBounds> {
        let i = self.linear_index(x, y).ok_or(OutOfBounds {
            x,
            y,
            size: self.size,
        })?;
        if self.tiles[i] != tile {
            self.tiles[i] = tile;
            self.bump_revision();
        }
        Ok(())
    }

    /// Set the tile at `(x, y)`. Silently no-ops for out-of-range coordinates.
    /// Spec lists "silently clamps" as an acceptable failure mode; this is
    /// the no-op variant when callers want it explicit.
    pub fn set_tile_clamped(&mut self, x: u32, y: u32, tile: Option<u16>) {
        if let Some(i) = self.linear_index(x, y) {
            if self.tiles[i] == tile {
                return;
            }
            self.tiles[i] = tile;
            self.bump_revision();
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
        }
        Ok(())
    }

    fn bump_revision(&mut self) {
        self.revision = self.revision.wrapping_add(1).max(1);
    }
}

fn cell_count(size: UVec2) -> usize {
    (size.x as usize).saturating_mul(size.y as usize)
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;

    fn tile_data_handle() -> Handle<TileData> {
        Handle::<TileData>::new(AssetId::new())
    }

    fn tileset_handle() -> Handle<Tileset> {
        Handle::<Tileset>::new(AssetId::new())
    }

    #[test]
    fn empty_constructor_fills_with_none() {
        let m = Tilemap::empty(tileset_handle(), tile_data_handle(), UVec2::new(3, 2), 0, 0);
        assert_eq!(m.tiles.len(), 6);
        assert!(m.tiles.iter().all(|t| t.is_none()));
    }

    #[test]
    fn empty_constructor_defaults_to_orthogonal_projection() {
        let m = Tilemap::empty(tileset_handle(), tile_data_handle(), UVec2::new(2, 2), 0, 0);
        assert_eq!(m.projection, Projection::Orthogonal);
    }

    #[test]
    fn with_projection_overrides_default() {
        let m = Tilemap::empty(tileset_handle(), tile_data_handle(), UVec2::new(2, 2), 0, 0)
            .with_projection(Projection::Isometric);
        assert_eq!(m.projection, Projection::Isometric);
    }

    #[test]
    fn size_zero_tilemap_has_no_cells_and_reports_empty() {
        let m = Tilemap::empty(tileset_handle(), tile_data_handle(), UVec2::ZERO, 0, 0);
        assert_eq!(m.cell_count(), 0);
        assert!(m.is_empty());
        assert!(m.tiles.is_empty());
    }

    #[test]
    fn size_with_one_zero_axis_is_empty() {
        let m = Tilemap::empty(
            tileset_handle(),
            tile_data_handle(),
            UVec2::new(0, 32),
            0,
            0,
        );
        assert!(m.is_empty());
        assert_eq!(m.cell_count(), 0);
    }

    #[test]
    fn with_tiles_rejects_length_mismatch() {
        let err = Tilemap::with_tiles(
            tileset_handle(),
            tile_data_handle(),
            UVec2::new(4, 4),
            0,
            0,
            vec![None; 10],
        )
        .expect_err("length mismatch must fail");
        assert_eq!(
            err,
            TileDataLenMismatch {
                expected: 16,
                actual: 10
            }
        );
    }

    #[test]
    fn linear_index_is_row_major() {
        let m = Tilemap::empty(tileset_handle(), tile_data_handle(), UVec2::new(4, 3), 0, 0);
        assert_eq!(m.linear_index(0, 0), Some(0));
        assert_eq!(m.linear_index(3, 0), Some(3));
        assert_eq!(m.linear_index(0, 1), Some(4));
        assert_eq!(m.linear_index(3, 2), Some(11));
        assert_eq!(m.linear_index(4, 0), None);
        assert_eq!(m.linear_index(0, 3), None);
    }

    #[test]
    fn set_tile_in_bounds_succeeds_and_reads_back() {
        let mut m = Tilemap::empty(tileset_handle(), tile_data_handle(), UVec2::new(4, 3), 0, 0);
        let before = m.revision;
        m.set_tile(2, 1, Some(7)).expect("in-bounds set");
        assert_eq!(m.get_tile(2, 1), Some(7));
        assert!(m.revision > before);
        // Sibling cell still empty.
        assert!(m.get_tile(2, 2).is_none());
    }

    #[test]
    fn unchanged_tile_write_does_not_bump_revision() {
        let mut m = Tilemap::empty(tileset_handle(), tile_data_handle(), UVec2::new(2, 2), 0, 0);
        let before = m.revision;
        m.set_tile(1, 1, None).expect("in-bounds set");
        assert_eq!(m.revision, before);
    }

    #[test]
    fn set_tile_out_of_bounds_errors_with_coords() {
        let mut m = Tilemap::empty(tileset_handle(), tile_data_handle(), UVec2::new(4, 3), 0, 0);
        let err = m.set_tile(4, 0, Some(1)).expect_err("OOB x must error");
        assert_eq!(
            err,
            OutOfBounds {
                x: 4,
                y: 0,
                size: UVec2::new(4, 3)
            }
        );
        let err = m.set_tile(0, 3, Some(1)).expect_err("OOB y must error");
        assert_eq!(err.y, 3);
    }

    #[test]
    fn set_tile_clamped_is_silent_no_op_outside_bounds() {
        let mut m = Tilemap::empty(tileset_handle(), tile_data_handle(), UVec2::new(2, 2), 0, 0);
        m.set_tile_clamped(99, 99, Some(7));
        assert!(m.tiles.iter().all(|t| t.is_none()));
    }

    #[test]
    fn apply_tile_data_replaces_tiles_when_length_matches() {
        let mut m = Tilemap::empty(tileset_handle(), tile_data_handle(), UVec2::new(2, 2), 0, 0);
        let data = TileData {
            tiles: vec![Some(0), None, Some(1), Some(2)],
        };
        let before = m.revision;
        m.apply_tile_data(&data).expect("matching length");
        assert_eq!(m.tiles, vec![Some(0), None, Some(1), Some(2)]);
        assert!(m.revision > before);
        let after = m.revision;
        m.apply_tile_data(&data).expect("same payload");
        assert_eq!(m.revision, after);
    }

    #[test]
    fn iso_local_to_grid_inverts_iso_grid_to_local() {
        let tws = Vec2::new(1.0, 0.5);
        for g in [
            Vec2::new(0.0, 0.0),
            Vec2::new(3.5, -1.25),
            Vec2::new(-2.0, 7.0),
            Vec2::new(0.5, 0.5),
        ] {
            let back = iso_local_to_grid(iso_grid_to_local(g, tws), tws);
            assert!(
                (back - g).abs().max_element() < 1e-5,
                "round trip for {g:?} gave {back:?}"
            );
        }
    }

    #[test]
    fn cell_centre_round_trips_through_cell_from_local() {
        let tws = Vec2::new(0.16, 0.08);
        for projection in [Projection::Orthogonal, Projection::Isometric] {
            for cell in [
                IVec2::new(0, 0),
                IVec2::new(7, 3),
                IVec2::new(-4, 9),
                IVec2::new(-1, -1),
                IVec2::new(255, 255),
            ] {
                let centre = projection.cell_centre_local(cell, tws);
                let back = projection.cell_from_local(centre, tws);
                assert_eq!(back, cell, "{projection:?} round trip for {cell:?}");
            }
        }
    }

    #[test]
    fn orthogonal_cell_centre_offsets_from_min_corner_origin() {
        let tws = Vec2::new(1.0, 0.5);
        let c = Projection::Orthogonal.cell_centre_local(IVec2::new(0, 0), tws);
        assert!((c - Vec2::new(0.5, 0.25)).abs().max_element() < 1e-6);
        let c = Projection::Orthogonal.cell_centre_local(IVec2::new(2, 1), tws);
        assert!((c - Vec2::new(2.5, 0.75)).abs().max_element() < 1e-6);
    }

    #[test]
    fn isometric_cell_centre_matches_renderer_formula() {
        // Mirrors the frame_prep/shader cases: tile_world_size (1, 0.5),
        // centre = ((gx-gy)*0.5, -(gx+gy)*0.25).
        let tws = Vec2::new(1.0, 0.5);
        let cases = [
            (IVec2::new(0, 0), Vec2::new(0.0, 0.0)),
            (IVec2::new(1, 0), Vec2::new(0.5, -0.25)),
            (IVec2::new(0, 1), Vec2::new(-0.5, -0.25)),
            (IVec2::new(2, 1), Vec2::new(0.5, -0.75)),
        ];
        for (cell, expected) in cases {
            let c = Projection::Isometric.cell_centre_local(cell, tws);
            assert!(
                (c - expected).abs().max_element() < 1e-6,
                "iso centre for {cell:?} = {c:?}, expected {expected:?}"
            );
        }
    }

    #[test]
    fn orthogonal_cells_own_their_min_edges() {
        let tws = Vec2::new(1.0, 1.0);
        // A point exactly on cell (1, 1)'s min corner belongs to (1, 1).
        assert_eq!(
            Projection::Orthogonal.cell_from_local(Vec2::new(1.0, 1.0), tws),
            IVec2::new(1, 1)
        );
        // Just below it belongs to (0, 0).
        assert_eq!(
            Projection::Orthogonal.cell_from_local(Vec2::new(0.999, 0.999), tws),
            IVec2::new(0, 0)
        );
        // Negative side: (-0.001, -0.001) is inside cell (-1, -1).
        assert_eq!(
            Projection::Orthogonal.cell_from_local(Vec2::new(-0.001, -0.001), tws),
            IVec2::new(-1, -1)
        );
    }

    #[test]
    fn isometric_cell_from_local_picks_the_containing_diamond() {
        let tws = Vec2::new(1.0, 0.5);
        // Slightly inside cell (1, 0)'s diamond, off-centre toward (0, 0).
        let near_edge = iso_grid_to_local(Vec2::new(0.6, 0.0), tws);
        assert_eq!(
            Projection::Isometric.cell_from_local(near_edge, tws),
            IVec2::new(1, 0)
        );
        let near_origin = iso_grid_to_local(Vec2::new(0.4, 0.0), tws);
        assert_eq!(
            Projection::Isometric.cell_from_local(near_origin, tws),
            IVec2::new(0, 0)
        );
    }

    #[test]
    fn apply_tile_data_rejects_length_mismatch() {
        let mut m = Tilemap::empty(tileset_handle(), tile_data_handle(), UVec2::new(2, 2), 0, 0);
        let data = TileData {
            tiles: vec![Some(0), Some(1)],
        };
        let err = m.apply_tile_data(&data).expect_err("length mismatch");
        assert_eq!(
            err,
            TileDataLenMismatch {
                expected: 4,
                actual: 2
            }
        );
    }
}
