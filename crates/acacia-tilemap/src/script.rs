//! Script-facing API re-exports, one module per dimension as the C# API
//! splits them into `Tilemap2D` and `Tilemap3D`, and one for the grid
//! settings both share.

/// The stagger settings of staggered and hexagonal grids, shared by
/// `Tilemap2D` and `Tilemap3D`.
#[cfg(any(feature = "tilemap2d", feature = "tilemap3d"))]
pub mod tilemap {
    pub use crate::grid::TilemapStaggerAxis;
    pub use crate::grid::TilemapStaggerIndex;
}

/// The 2D tilemap: its node, tile and tileset assets and animation clips.
pub mod tilemap2d {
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
}

/// The 3D tilemap: its node, cell and tile assets and orientation types.
#[cfg(feature = "tilemap3d")]
pub mod tilemap3d {
    pub use crate::tilemap3d::CellAxis;
    pub use crate::tilemap3d::CellHit;
    pub use crate::tilemap3d::CellOrientation;
    pub use crate::tilemap3d::TileCell3D;
    pub use crate::tilemap3d::TileData3D;
    pub use crate::tilemap3d::Tilemap3D;
    pub use crate::tilemap3d::Tilemap3DSettingError;
    pub use crate::tilemap3d::TilemapBoundsError3D;
    pub use crate::tilemap3d::TilemapCellLayout;
    pub use crate::tilemap3d::Tileset3D;
}
