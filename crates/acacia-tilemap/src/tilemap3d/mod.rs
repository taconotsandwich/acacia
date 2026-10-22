//! `Tilemap3D`: a sparse, chunked 3D grid of mesh tiles.
//!
//! - [`CellOrientation`] and [`CellAxis`]: the 24 axis-aligned rotations a
//!   cell can take
//! - [`TileCell3D`], [`Chunk3D`] and [`TileData3D`]: cells kept in
//!   16x16x16 chunks, only where a cell was set, with bounds that grow
//! - [`Tilemap3D`]: the component, with cell, local and world coordinates

mod cells;
mod coordinates;
mod orientation;
mod tilemap;

pub use cells::{
    chunk_cell, chunk_key, local_index, Chunk3D, TileCell3D, TileData3D, TilemapBoundsError3D,
    CHUNK_SIZE,
};
pub use orientation::{CellAxis, CellOrientation};
pub use tilemap::{Tilemap3D, Tilemap3DSettingError};

#[cfg(test)]
#[path = "../tests/tilemap3d/mod.rs"]
mod tests;
