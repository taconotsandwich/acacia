//! Opt-in script surface for `Acacia.Engine.Tilemap2D`.

pub use crate::TileCell2D;
pub use crate::TileData2D;
pub use crate::TileDataLenMismatch;
#[cfg(feature = "tilemap2d")]
pub use crate::Tilemap2D;
#[cfg(feature = "tilemap2d")]
pub use crate::TilemapAnimationClip;
#[cfg(feature = "tilemap2d")]
pub use crate::TilemapAnimationFrame;
pub use crate::TilemapBoundsError2D;
#[cfg(feature = "tilemap2d")]
pub use crate::TilemapProjection;
#[cfg(feature = "tilemap2d")]
pub use crate::TilemapTintError;
#[cfg(feature = "tilemap2d")]
pub use crate::Tileset2D;
