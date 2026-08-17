//! Query API types — filter struct, hit / overlap result structs, query
//! shape enum. The actual query *methods* live on
//! [`crate::resources::PhysicsWorld2D`] and on the
//! [`crate::app_ext::AppQueriesExt2D`] extension trait.
//!
//! Mirrors [`crates/acacia-physics/src/queries.rs`](crates/acacia-physics/src/queries.rs)
//! with 2D types. `hit_backfaces` is omitted (rapier 2D doesn't expose an
//! equivalent; `solid: bool` is exposed per-call on the world-level method).

use acacia_core::Entity;
use glam::Vec2;

/// Filter for physics queries. `None` for `layers` means "all layers".
#[derive(Debug, Clone, Copy, Default)]
pub struct PhysicsQuery2D {
    pub layers: Option<u32>,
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
}

#[derive(Debug, Clone, Copy)]
pub struct PhysicsHit2D {
    pub entity: Entity,
    pub point: Vec2,
    pub normal: Vec2,
    pub distance: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct OverlapHit2D {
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
mod tests {
    use super::*;

    #[test]
    fn physics_query_default() {
        let q = PhysicsQuery2D::default();
        assert!(q.layers.is_none());
        assert_eq!(q.trigger_mode, QueryTriggerMode2D::UseGlobal);
        assert!(q.ignore.is_none());
    }

    #[test]
    fn trigger_mode_default_is_use_global() {
        assert_eq!(QueryTriggerMode2D::default(), QueryTriggerMode2D::UseGlobal);
    }
}
