//! `Collider2D` shape enum and `ColliderProps2D` companion component.

use acacia_ecs::Component;
use glam::Vec2;
use serde::{Deserialize, Serialize};

use super::material::PhysicsMaterial2D;

/// 2D collider shape.
///
/// Variants:
/// * `Circle { radius }` — round disc.
/// * `Box { half_extents }` — axis-aligned rectangle.
/// * `Capsule { half_height, radius }` — capsule whose axis is the local
///   **Y** axis (`SharedShape::capsule_y` semantics in rapier2d 0.32). The
///   total length is `2 * half_height + 2 * radius`.
/// * `Polygon { vertices }` — **convex** polygon. Vertices must be supplied
///   in counter-clockwise order and form a convex polyline; non-convex input
///   is rejected by rapier (the shape build returns `None` and the collider
///   is skipped with a `tracing::warn!`). Concave decomposition is out of
///   scope for slice B.
/// * `Edge { a, b }` — infinitely thin line segment between two points.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Component)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum Collider2D {
    Circle { radius: f32 },
    Box { half_extents: Vec2 },
    Capsule { half_height: f32, radius: f32 },
    Polygon { vertices: Vec<Vec2> },
    Edge { a: Vec2, b: Vec2 },
}

impl Collider2D {
    pub fn circle(radius: f32) -> Self {
        Self::Circle { radius }
    }
    pub fn rect(half_extents: Vec2) -> Self {
        Self::Box { half_extents }
    }
    /// Construct a vertical (local-Y axis) capsule. `half_height` is half the
    /// straight section; the capsule's total extent along Y is
    /// `2 * half_height + 2 * radius`.
    pub fn capsule(half_height: f32, radius: f32) -> Self {
        Self::Capsule {
            half_height,
            radius,
        }
    }
    /// Construct a convex polygon collider. Caller must supply vertices in
    /// counter-clockwise order and ensure the shape is convex; non-convex
    /// input is rejected at the rapier layer and the collider is skipped.
    pub fn polygon(vertices: Vec<Vec2>) -> Self {
        Self::Polygon { vertices }
    }
    /// Construct an edge (line segment) collider between two endpoints.
    pub fn edge(a: Vec2, b: Vec2) -> Self {
        Self::Edge { a, b }
    }
}

/// Per-collider properties. `material` carries friction / restitution / combine
/// rules — see `PhysicsMaterial2D`. When the field is at its `Default`, the
/// rapier defaults for friction and restitution apply (0.5 / 0.0).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Component)]
#[serde(default)]
pub struct ColliderProps2D {
    #[serde(default)]
    pub filter: acacia_ecs::CollisionFilter,
    pub offset: Vec2,
    pub is_trigger: bool,
    pub material: PhysicsMaterial2D,
    pub density: f32,
    pub contact_skin: f32,
}

impl Default for ColliderProps2D {
    fn default() -> Self {
        Self {
            filter: acacia_ecs::CollisionFilter::default(),
            offset: Vec2::ZERO,
            is_trigger: false,
            material: PhysicsMaterial2D::default(),
            density: 1.0,
            contact_skin: 0.0,
        }
    }
}

#[cfg(test)]
#[path = "../tests/components/collider/mod.rs"]
mod tests;

impl acacia_ecs::EnableableComponent for Collider2D {}
