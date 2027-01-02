//! Query API types — filter struct and hit / overlap result structs. Shape
//! queries take a [`crate::ColliderShape2D`]. The query methods live on
//! [`crate::resources::PhysicsWorld2D`].
//!
//! Mirrors [`crates/acacia-physics3d/src/queries.rs`](crates/acacia-physics3d/src/queries.rs)
//! with 2D types. `hit_backfaces` is omitted because 2D queries have no
//! backface distinction.

use acacia_core::{Entity, Vector2};
use acacia_ecs::PhysicsLayerMask;

/// Filter for physics queries. `None` for `layers` means "all layers".
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct PhysicsQueryFilter2D {
    pub layers: Option<PhysicsLayerMask>,
    pub trigger_mode: QueryTriggerMode2D,
    pub ignore: Option<Entity>,
}

impl PhysicsQueryFilter2D {
    /// This filter seeing only colliders that are on a layer of `layers`.
    #[must_use]
    pub fn with_layers(mut self, layers: PhysicsLayerMask) -> Self {
        self.layers = Some(layers);
        self
    }

    /// This filter with the trigger rule `trigger_mode`.
    #[must_use]
    pub fn with_trigger_mode(mut self, trigger_mode: QueryTriggerMode2D) -> Self {
        self.trigger_mode = trigger_mode;
        self
    }

    /// This filter not seeing the colliders of `entity`.
    #[must_use]
    pub fn with_ignore(mut self, entity: Entity) -> Self {
        self.ignore = Some(entity);
        self
    }
}

/// Whether queries should hit sensor (trigger) colliders. `UseGlobal` resolves
/// to `Collide`.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum QueryTriggerMode2D {
    #[default]
    UseGlobal,
    Ignore,
    Collide,
    Only,
}

#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct PhysicsHit2D {
    pub entity: Entity,
    /// The point on the hit collider: where the shapes touch for a shape cast,
    /// where the ray enters for a raycast.
    pub point: Vector2,
    pub normal: Vector2,
    pub distance: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct PhysicsOverlap2D {
    pub entity: Entity,
}

#[cfg(test)]
#[path = "tests/queries/mod.rs"]
mod tests;
