//! Query API types — filter struct and hit / overlap result structs. Shape
//! queries take a [`crate::ColliderShape2D`]. The query methods live on
//! [`crate::resources::PhysicsWorld2D`].
//!
//! Mirrors [`crates/acacia-physics3d/src/queries.rs`](crates/acacia-physics3d/src/queries.rs)
//! with 2D types. `hit_backfaces` is omitted because 2D queries have no
//! backface distinction.

use acacia_core::{Entity, Vector2};
use acacia_physics_core::PhysicsLayerMask;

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
    pub point: Vector2,
    pub normal: Vector2,
    pub distance: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhysicsOverlap2D {
    pub entity: Entity,
}

#[cfg(test)]
#[path = "tests/queries/mod.rs"]
mod tests;
