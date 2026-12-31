//! Shared dimension-neutral tilemap grid math, stagger settings, and cell-data
//! hydration shared by `acacia-tilemap` (2D) and `acacia-tilemap3d` (3D).

#![forbid(unsafe_code)]

mod auto_tile;
mod auto_tile_solver;
mod grid;
mod hydration;
mod scene_tiles;

pub use auto_tile::{
    AutoTile, AutoTileError, AutoTileMode, AutoTileSet, AutoTileTerrain, AutoTileTransforms, AutoTileValidationError,
    DEFAULT_AUTO_TILE_WEIGHT, MAX_AUTO_TILE_TERRAINS, PEERING_SLOTS_4_SIDED, PEERING_SLOTS_HEX, StoredAutoTile,
    StoredAutoTileSet, StoredAutoTileTerrain,
};
pub use grid::{TilemapStaggerAxis, TilemapStaggerIndex, iso_grid_to_local, iso_local_to_grid};

/// Engine-internal grid layout, auto-tile validation/solver and cell-data
/// hydration helpers shared by the 2D and 3D tilemap runtime crates.
pub mod engine {
    pub use crate::auto_tile::{
        AutoTileFfiError, auto_tile_mode_name, inferred_auto_tile_terrain, is_slot_active, validate_runtime_auto_tiles,
        validate_stored_auto_tiles,
    };
    pub use crate::auto_tile_solver::{
        AutoTileCandidate, AutoTileSetKind, CellRequirement, CellSnapshot, NeighborContext, PickParams,
        auto_tile_cell_seed, check_set_and_terrain, check_set_index, classify_set, compute_requirement,
        enclosing_sides_4, enclosing_sides_hex, horizontal_ring_count, pick_candidate,
    };
    pub use crate::grid::{CellEdges, GridKind, GridLayout, MAX_NEIGHBORS, Stagger};
    pub use crate::hydration::{HydratableTilemap, hydrate_tilemaps};
    pub use crate::scene_tiles::{
        SceneTileEdits, SceneTileError, SceneTileInstances, SceneTileKey, report_scene_tile_refusal, spawn_scene_tile,
    };
}

/// Opt-in script surface for `Acacia.Engine.Tilemap`.
pub mod script {
    pub use crate::auto_tile::AutoTileError;
    pub use crate::grid::{TilemapStaggerAxis, TilemapStaggerIndex};
}
