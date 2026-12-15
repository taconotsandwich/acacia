//! Query API types — filter struct, hit / overlap result structs, and query
//! shape enum. The query methods live on [`crate::resources::PhysicsWorld2D`].
//!
//! Mirrors [`crates/acacia-physics3d/src/queries.rs`](crates/acacia-physics3d/src/queries.rs)
//! with 2D types. `hit_backfaces` is omitted because 2D queries have no
//! backface distinction.

use acacia_core::Entity;
use acacia_physics_core::PhysicsLayerMask;
use glam::Vec2;

/// Filter for physics queries. `None` for `layers` means "all layers".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PhysicsQueryFilter2D {
    pub layers: Option<PhysicsLayerMask>,
    pub trigger_mode: QueryTriggerMode2D,
    pub ignore: Option<Entity>,
}

/// Whether queries should hit sensor (trigger) colliders. `UseGlobal` resolves
/// to `Collide`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QueryTriggerMode2D {
    #[default]
    UseGlobal,
    Ignore,
    Collide,
    Only,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhysicsHit2D {
    pub entity: Entity,
    pub point: Vec2,
    pub normal: Vec2,
    pub distance: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysicsOverlap2D {
    pub entity: Entity,
}

/// Shape used in shapecasts and overlap queries.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum QueryShape2D {
    Circle { radius: f32 },
    Box { half_extents: Vec2 },
    Capsule { half_height: f32, radius: f32 },
}

#[cfg(test)]
#[path = "tests/queries/mod.rs"]
mod tests;
