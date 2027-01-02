//! Tilemap → physics collider generation.
//!
//! When a [`Tilemap2D`] with collision data is added or modified, generate
//! merged `acacia_physics2d::Collider2D` shapes
//! attached to the tilemap entity as child entities. Two passes:
//!
//! 1. **Greedy merge of `TileCollision2D::Full` cells** into rectangles, emitted
//!    as `ColliderShape2D::Box` children. Greedy merging is local to fixed 64×64
//!    chunks, so an all-solid 10×10 region produces exactly one box while
//!    edits never change geometry owned by another chunk. The output
//!    rectangles are pairwise disjoint.
//! 2. **Per-tile custom shapes** (`TileCollision2D::Shape(points)`) are never
//!    merged — each becomes its own `ColliderShape2D::Polygon` child.
//!
//! ## Opt-in
//!
//! Generation only runs for tilemap entities that already carry a
//! [`Rigidbody2D`] — most often `BodyType::Static`. Without a body the system
//! is a no-op; the user opts in by attaching one. This avoids surprise physics
//! behaviour and matches the pattern physics2d's `ChildColliderQuery2D` uses
//! to resolve children onto a parent body.
//!
//! ## Coordinate convention
//!
//! For **orthogonal** layers the tilemap entity's `WorldTransform2D.position`
//! is the **world position of cell `(0, 0)`'s min corner** (matches
//! `frame_prep` and `visible_tile_range`). A child collider's
//! `Transform2D.position` is therefore the cell-min-relative offset to
//! the child's chosen anchor:
//!
//! - `ColliderShape2D::Box` is centred on the child entity, so the child sits at
//!   the merged rect's *centre* in tilemap-local world units.
//! - `ColliderShape2D::Polygon` vertices are interpreted relative to the child
//!   entity, so the child sits at the tile's *min corner* and the polygon
//!   vertices are the original tile-local pixel coords divided by the
//!   project's `PixelsPerUnit`.
//!
//! For **isometric** layers the origin is the world position of cell
//! `(0, 0)`'s *centre* and cell `(gx, gy)` occupies the diamond centred at
//! `((gx - gy) * tw / 2, -(gx + gy) * th / 2)` — rows grow toward the viewer
//! (down-screen in a +Y-up world), the image of the centred unit grid square
//! under the iso linear map (matches `frame_prep`'s quad placement). Merged
//! `Full` rectangles therefore map to **parallelogram polygons** (the linear
//! image of the merged grid rect; cell diamonds tile the plane, so the union
//! is exact), and `Shape` children sit at the cell diamond's bounding-box min
//! corner so the tile-local pixel-coordinate convention carries over
//! unchanged.
//!
//! ## Idempotence
//!
//! The system records the tilemap revision and cheap non-tile dependency
//! signature on the tilemap entity as [`TilemapColliderState`]. On subsequent
//! ticks it skips entities whose revision and dependencies still match. A tile
//! edit compares what the dirty chunks' children are built from and replaces
//! only the children it changes; projection, size, tileset, bulk data, and
//! pixels-per-unit changes replace every child.

mod dependencies;
mod generation;
mod geometry;
mod system;

pub use dependencies::TilemapColliderState;
pub use system::generate_tilemap_2d_colliders_system;

use acacia_core::Entity;
use acacia_ecs::Component;

use crate::tilemap::TilemapCollisionChunk;

#[cfg(test)]
use acacia_ecs::transform2d::Transform2D;
#[cfg(test)]
use acacia_physics2d::{Collider2D, ColliderShape2D};

#[cfg(test)]
use crate::tilemap::{Tilemap2D, TilemapProjection};

#[cfg(test)]
#[path = "tests/collision/test_support/mod.rs"]
mod test_support;

/// Marker attached to every child entity spawned by
/// [`generate_tilemap_2d_colliders_system`]. Identifies who to despawn when
/// every chunk regenerates. A clone of the tilemap leaves these children
/// out; the copy generates its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Component)]
#[component(clone = skip_entity)]
pub struct TilemapColliderChild {
    pub tilemap: Entity,
    pub chunk: TilemapCollisionChunk,
}

#[cfg(test)]
#[path = "tests/collision/mod.rs"]
mod tests;
