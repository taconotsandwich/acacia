//! Query API types — filter struct, hit / overlap result structs, query
//! shape enum. The actual query *methods* live on
//! [`crate::resources::PhysicsWorld2D`] and on the
//! [`crate::app_ext::AppQueriesExt2D`] extension trait.
//!
//! Mirrors [`crates/acacia-physics3d/src/queries.rs`](crates/acacia-physics3d/src/queries.rs)
//! with 2D types. `hit_backfaces` is omitted (rapier 2D doesn't expose an
//! equivalent; `solid: bool` is exposed per-call on the world-level method).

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

/// Whether queries should hit sensor (trigger) colliders. Slice B1 resolves
/// `UseGlobal` to `Collide` (matches Unity 2D's `Physics2D.queriesHitTriggers
/// = true` default). A future `PhysicsConfig2D.queries_hit_triggers` will
/// supply the resolved global value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum QueryTriggerMode2D {
    #[default]
    UseGlobal,
    Ignore,
    Collide,
    Only,
}

#[derive(Debug, Clone, Copy)]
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

/// Shape used in shapecasts and overlap queries. `Capsule` is query-only in
/// slice B1 — no matching `Collider2D::Capsule` variant exists yet
/// (deferred to B2).
#[derive(Debug, Clone, Copy)]
pub enum QueryShape2D {
    Circle { radius: f32 },
    Box { half_extents: Vec2 },
    Capsule { half_height: f32, radius: f32 },
}

#[cfg(test)]
#[path = "tests/queries/mod.rs"]
mod tests;
