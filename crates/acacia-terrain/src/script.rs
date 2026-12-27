//! Explicit opt-in script-facing API re-exports for `acacia-terrain`.

#[cfg(feature = "terrain3d")]
pub use crate::{
    StreamingConfig, Terrain3D, TerrainData, TerrainStreamingSource, TerrainTileContent, TerrainTileData,
    TerrainTileError,
};
