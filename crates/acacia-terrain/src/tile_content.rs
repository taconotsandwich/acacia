//! Tile content a script supplies for a `Terrain3D` cell, and why a tile call
//! is refused.
//!
//! Terrain structure (grid, tile size, height range, formats) stays authored
//! in the `TerrainData` asset; a script supplies only the content of a cell.
//! The checks and writes over this content are the `engine::terrain3d` tile
//! functions, which the C ABI and the Rust script calls both run.

/// Content for one terrain tile, supplied through `Terrain3D::create_tile`
/// and `Terrain3D::update_tile`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[non_exhaustive]
pub struct TerrainTileContent<'a> {
    /// Required. World-space heights for the tile, `resolution * resolution`
    /// values in row-major order.
    pub heights: &'a [f32],
    /// Optional. RGBA8 splat weights at the splat resolution
    /// (`splat_resolution * splat_resolution * 4` bytes); empty for the
    /// default single full-weight base layer.
    pub splats: &'a [u8],
    /// Optional. Per-vertex hole flags, `resolution * resolution` of them;
    /// empty for no holes.
    pub holes: &'a [bool],
}

impl<'a> TerrainTileContent<'a> {
    pub fn with_heights(mut self, heights: &'a [f32]) -> Self {
        self.heights = heights;
        self
    }

    pub fn with_splats(mut self, splats: &'a [u8]) -> Self {
        self.splats = splats;
        self
    }

    pub fn with_holes(mut self, holes: &'a [bool]) -> Self {
        self.holes = holes;
        self
    }
}

/// Why a terrain tile call was refused. C# `TerrainTileError` lists the same reasons in
/// the same order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[repr(u8)]
#[non_exhaustive]
pub enum TerrainTileError {
    /// The node carries no `Terrain3D`.
    #[error("the node carries no Terrain3D")]
    NotTerrain,
    /// The cell lies outside the terrain's grid.
    #[error("terrain tile coordinate is outside the grid")]
    OutsideGrid,
    /// The terrain's `TerrainData` has not loaded.
    #[error("Terrain3D.terrain_data handle is not loaded")]
    DataNotLoaded,
    /// The heightmap resolution squared overflows.
    #[error("terrain tile resolution overflows")]
    ResolutionOverflow,
    /// The heights are not `resolution * resolution` values.
    #[error("terrain tile heights must be resolution * resolution values")]
    HeightsLength,
    /// A height is not finite.
    #[error("terrain tile heights must be finite")]
    NonFiniteHeight,
    /// The splats are neither empty nor one RGBA8 splatmap.
    #[error("terrain tile splats must be empty or one RGBA8 splatmap at the splat resolution")]
    SplatsLength,
    /// The holes are neither empty nor `resolution * resolution` flags.
    #[error("terrain tile holes must be empty or resolution * resolution flags")]
    HolesLength,
    /// The terrain has not spawned a tile entity for the cell yet; its
    /// streaming spawns one for every cell on its first tick.
    #[error("the terrain has not spawned a tile entity for the cell yet")]
    NotSpawned,
    /// The cell already holds a tile or is listed as an authored tile in
    /// `TerrainData`.
    #[error("terrain cell is already occupied")]
    Occupied,
    /// The tile at the cell is not resident (`Loaded` or `Active`).
    #[error("the terrain tile at the cell is not resident")]
    NotResident,
    /// A loader replaced the tile's data while the update ran.
    #[error("the terrain tile update raced a concurrent loader")]
    ReloadRaced,
    /// The cell holds no tile.
    #[error("no tile at the requested coordinate")]
    NoTile,
    /// The tile at the cell was streamed, not created by a script.
    #[error("only a script-created terrain tile can be released")]
    NotScripted,
}
