// ---------------------------------------------------------------------------
// Terrain tile content FFI
// ---------------------------------------------------------------------------
//
// Spec the design notes §6/§8: terrain STRUCTURE (grid size, tile size,
// height range, formats) stays authored in the `TerrainData` asset. The
// modules below let C# scripts supply tile CONTENT into that authored
// frame at runtime.

#[path = "common.rs"]
mod common;

#[path = "write.rs"]
mod write;
pub use write::{acacia_terrain_create_tile, acacia_terrain_update_tile};

#[path = "heights.rs"]
mod heights;
pub use heights::{acacia_terrain_read_heights, acacia_terrain_write_heights};

#[path = "lifecycle.rs"]
mod lifecycle;
pub use lifecycle::{acacia_terrain_get_tile_state, acacia_terrain_release_tile};
