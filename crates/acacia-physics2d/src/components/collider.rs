//! `Collider2D` shape enum and `ColliderProps2D` companion component.

use acacia_ecs::Component;
use glam::Vec2;
use serde::{Deserialize, Serialize};

pub type ColliderProps2D = acacia_physics_core::ColliderProps<Vec2>;

/// 2D collider shape.
///
/// Variants:
/// * `Circle { radius }` — round disc.
/// * `Box { half_extents }` — axis-aligned rectangle.
/// * `Capsule { half_height, radius }` — capsule whose axis is the local
///   **Y** axis (`SharedShape::capsule_y` semantics in rapier2d 0.32). The
///   total length is `2 * half_height + 2 * radius`.
/// * `Polygon { vertices }` — simple convex or concave polygon in either
///   winding. Concave outlines are decomposed into convex parts. Outlines
///   with fewer than three vertices, non-finite coordinates, self-intersections
///   or no area are skipped by rapier with a `tracing::warn!`.
/// * `Edge { points }` — infinitely thin open polyline through `points`, one
///   segment between each consecutive pair. It needs at least
///   [`Collider2D::EDGE_MIN_POINTS`] finite points (see
///   [`Collider2D::is_valid_edge`]); anything else is refused by the FFI and
///   skipped by the rapier layer with a `tracing::warn!`. Repeat the first
///   point at the end to close the outline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Component)]
#[serde(tag = "shape", rename_all = "snake_case")]
#[component(enableable)]
pub enum Collider2D {
    Circle { radius: f32 },
    Box { half_extents: Vec2 },
    Capsule { half_height: f32, radius: f32 },
    Polygon { vertices: Vec<Vec2> },
    Edge { points: Vec<Vec2> },
}

impl Collider2D {
    /// Fewest points an `Edge` polyline needs: one segment.
    pub const EDGE_MIN_POINTS: usize = 2;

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
        Self::Capsule { half_height, radius }
    }
    /// Construct a simple convex or concave polygon collider in either winding.
    /// Invalid outlines are skipped at the rapier layer with a warning.
    pub fn polygon(vertices: Vec<Vec2>) -> Self {
        Self::Polygon { vertices }
    }
    /// Construct an edge collider: an open polyline through `points`. See
    /// [`Collider2D::is_valid_edge`] for what the backend accepts.
    pub fn edge(points: Vec<Vec2>) -> Self {
        Self::Edge { points }
    }

    /// Whether `points` form a usable edge polyline: at least
    /// [`Collider2D::EDGE_MIN_POINTS`] points, every coordinate finite. The
    /// FFI setter and the rapier backend both apply this rule.
    pub fn is_valid_edge(points: &[Vec2]) -> bool {
        points.len() >= Self::EDGE_MIN_POINTS && points.iter().all(|point| point.is_finite())
    }
}

#[cfg(test)]
#[path = "../tests/components/collider/mod.rs"]
mod tests;
