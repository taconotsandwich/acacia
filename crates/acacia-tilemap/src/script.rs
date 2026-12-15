//! Script-facing API re-exports.

pub use crate::TileData2D;
#[cfg(feature = "tilemap2d")]
pub use crate::Tilemap2D;
#[cfg(feature = "tilemap2d")]
pub use crate::TilemapAnimationClip;
#[cfg(feature = "tilemap2d")]
pub use crate::Tileset2D;
#[cfg(feature = "tilemap3d")]
pub use crate::tilemap3d::CellAxis;
#[cfg(feature = "tilemap3d")]
pub use crate::tilemap3d::CellHit;
#[cfg(feature = "tilemap3d")]
pub use crate::tilemap3d::CellOrientation;
#[cfg(feature = "tilemap3d")]
pub use crate::tilemap3d::TileCell3D;
#[cfg(feature = "tilemap3d")]
pub use crate::tilemap3d::TileData3D;
#[cfg(feature = "tilemap3d")]
pub use crate::tilemap3d::Tilemap3D;
#[cfg(feature = "tilemap3d")]
pub use crate::tilemap3d::Tileset3D;
