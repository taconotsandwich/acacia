use std::collections::HashMap;

use crate::tiled::TileCoord;

/// Output of a tile-aware bake: per-tile ATIL blobs keyed by [`TileCoord`].
///
/// The wrap-and-split bake pipeline first bakes the full mesh, then partitions
/// it into tile-sized fragments and serializes each fragment to ATIL bytes.
/// Empty tiles are elided so callers do not have to filter them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TiledBakeOutput {
    /// Per-tile ATIL bytes, addressable by [`TileCoord`].
    pub tiles: HashMap<TileCoord, Vec<u8>>,
    /// Uniform tile size (world units) used to partition the mesh.
    pub tile_size: f32,
}
