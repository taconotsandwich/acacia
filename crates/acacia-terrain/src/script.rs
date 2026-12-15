//! Script-facing API re-exports.

#[cfg(feature = "terrain3d")]
pub use crate::StreamingConfig;
#[cfg(feature = "terrain3d")]
pub use crate::Terrain3D;
#[cfg(feature = "terrain3d")]
pub use crate::TerrainData;
#[cfg(feature = "terrain3d")]
pub use crate::TerrainStreamingSource;
#[cfg(feature = "terrain3d")]
pub use crate::TerrainTileData;
#[cfg(feature = "terrain3d")]
pub use crate::TexelRect;
#[cfg(feature = "terrain2d")]
pub use crate::terrain2d::ShapeCornerKind;
#[cfg(feature = "terrain2d")]
pub use crate::terrain2d::ShapePoint;
#[cfg(feature = "terrain2d")]
pub use crate::terrain2d::ShapeProfile;
#[cfg(feature = "terrain2d")]
pub use crate::terrain2d::ShapeTangentMode;
#[cfg(feature = "terrain2d")]
pub use crate::terrain2d::Terrain2D;
