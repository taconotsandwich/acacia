//! Dimension-neutral tile addressing used by streaming and concrete navmeshes.

use acacia_core::Vector3;
use serde::{Deserialize, Serialize};

/// Integer coordinate identifying a tile in the navigation plane.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[non_exhaustive]
pub struct TileCoord {
    /// First navigation-plane tile index.
    pub x: i32,
    /// Second navigation-plane tile index.
    pub z: i32,
}

impl TileCoord {
    /// Construct a tile coordinate.
    pub const fn new(x: i32, z: i32) -> Self {
        Self { x, z }
    }

    /// Tile coordinate containing navigation-plane position `(x, z)`.
    pub fn from_world(x: f32, z: f32, tile_size: f32) -> Self {
        let size = tile_size.max(f32::MIN_POSITIVE);
        Self {
            x: (x / size).floor() as i32,
            z: (z / size).floor() as i32,
        }
    }

    /// Lower-left navigation-space corner for this tile.
    pub fn world_origin(self, tile_size: f32) -> Vector3 {
        Vector3::new(self.x as f32 * tile_size, 0.0, self.z as f32 * tile_size)
    }
}
