//! Explicit opt-in script-facing API re-exports for `acacia-terrain`.

#[cfg(all(feature = "native-scripts", feature = "terrain3d"))]
pub use crate::TerrainHit;
#[cfg(feature = "terrain3d")]
pub use crate::{
    StreamingConfig, Terrain3D, Terrain3DError, TerrainData, TerrainStreamingSource, TerrainTileContent,
    TerrainTileData, TerrainTileError,
};
