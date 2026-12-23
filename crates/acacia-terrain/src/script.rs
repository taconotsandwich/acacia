//! Script-facing API re-exports, one module per dimension as the C# API
//! splits them into `Terrain2D` and `Terrain3D`.

/// The 2D shape terrain: its node, the style of each point of its spline and the
/// profile it draws with.
#[cfg(feature = "terrain2d")]
pub mod terrain2d {
    pub use crate::terrain2d::ShapeCornerKind;
    pub use crate::terrain2d::ShapePointStyle;
    pub use crate::terrain2d::ShapeProfile;
    pub use crate::terrain2d::Terrain2D;
    pub use crate::terrain2d::TerrainError;
}

/// The 3D heightmap terrain: its node, data assets and streaming source.
#[cfg(feature = "terrain3d")]
pub mod terrain3d {
    pub use crate::StreamingConfig;
    pub use crate::Terrain3D;
    pub use crate::TerrainData;
    pub use crate::TerrainStreamingSource;
    pub use crate::TerrainTileContent;
    pub use crate::TerrainTileData;
    pub use crate::TerrainTileError;
}
