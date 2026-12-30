//! Tilemap -> 2D shadow occluder generation.
//!
//! When a [`Tilemap2D`] references a loaded [`Tileset2D`] with tile occluders,
//! [`generate_tilemap_2d_occluders_system`] attaches `acacia_light2d::ShadowCaster`
//! child entities per 64x64 dirty chunk:
//!
//! 1. **Full solid occluders** (`TileOccluder2D::SameAsCollision` paired with
//!    `TileCollision2D::Full`) greedy-merge into rectangles (orthogonal) or
//!    parallelograms (isometric) inside each chunk, or stay one polygon per
//!    cell on staggered and hexagonal grids.
//! 2. **Per-tile custom polygons** (`TileOccluder2D::Polygons` or
//!    `TileOccluder2D::SameAsCollision` with `TileCollision2D::Shape`) emit
//!    one `ShadowCaster` child per polygon with cell flips applied.

mod dependencies;
mod generation;
mod geometry;
mod system;

pub use dependencies::TilemapOccluderState;
pub use system::generate_tilemap_2d_occluders_system;

use acacia_core::Entity;
use acacia_ecs::Component;

use crate::tilemap::TilemapCollisionChunk;

/// Marker attached to every child entity spawned by
/// [`generate_tilemap_2d_occluders_system`]. Identifies which children to
/// despawn when a chunk regenerates or the tilemap is cleared or removed.
/// Cloning skips these children so the copy generates its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Component)]
#[component(clone = skip_entity)]
pub struct TilemapOccluderChild {
    pub tilemap: Entity,
    pub chunk: TilemapCollisionChunk,
}

#[cfg(test)]
#[path = "tests/occluder/mod.rs"]
mod tests;
