// ---------------------------------------------------------------------------
// Terrain tile content FFI
// ---------------------------------------------------------------------------
//
// Terrain STRUCTURE (grid size, tile size,
// height range, formats) stays authored in the `TerrainData` asset. The
// modules below let C# scripts supply tile CONTENT into that authored
// frame at runtime.

#[path = "common.rs"]
mod common;

#[path = "write.rs"]
mod write;
pub use write::{acacia_terrain3d_create_tile, acacia_terrain3d_update_tile};

#[path = "heights.rs"]
mod heights;
pub use heights::{acacia_terrain3d_read_heights, acacia_terrain3d_write_heights};

#[path = "lifecycle.rs"]
mod lifecycle;
pub use lifecycle::{acacia_terrain3d_get_tile_state, acacia_terrain3d_release_tile};
