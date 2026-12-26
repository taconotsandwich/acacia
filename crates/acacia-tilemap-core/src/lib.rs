//! Shared dimension-neutral tilemap grid math, stagger settings, and cell-data
//! hydration shared by `acacia-tilemap` (2D) and `acacia-tilemap3d` (3D).

#![forbid(unsafe_code)]

mod grid;
mod hydration;

pub use grid::{TilemapStaggerAxis, TilemapStaggerIndex, iso_grid_to_local, iso_local_to_grid};

/// Engine-internal grid layout and cell-data hydration helpers shared by the
/// 2D and 3D tilemap runtime crates.
pub mod engine {
    pub use crate::grid::{CellEdges, GridKind, GridLayout, MAX_NEIGHBORS, Stagger};
    pub use crate::hydration::{HydratableTilemap, hydrate_tilemaps};
}

/// Opt-in script surface for `Acacia.Engine.Tilemap`.
pub mod script {
    pub use crate::grid::{TilemapStaggerAxis, TilemapStaggerIndex};
}
