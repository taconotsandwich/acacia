//! `Collider2D` component and its `ColliderShape2D`.

use acacia_core::Vector2;
use serde::{Deserialize, Serialize};

pub type Collider2D = acacia_physics_core::Collider<Vector2, ColliderShape2D>;

/// The shape of a [`Collider2D`]; physics queries take the same shapes.
///
/// Variants:
/// * `Circle { radius }` — round disc.
/// * `Box { half_extents }` — axis-aligned rectangle.
/// * `Capsule { half_height, radius }` — capsule whose axis is the local
///   **Y** axis. The total length is `2 * half_height + 2 * radius`.
/// * `Polygon { vertices }` — simple convex or concave polygon in either
///   winding. Concave outlines are decomposed into convex parts. Outlines
///   with fewer than three vertices, non-finite coordinates, self-intersections
///   or no area are skipped by the backend with a `tracing::warn!`.
/// * `Edge { points }` — infinitely thin open polyline through `points`, one
///   segment between each consecutive pair. It needs at least
///   [`crate::engine::EDGE_MIN_POINTS`] finite points (see
///   [`crate::engine::is_valid_edge`]); anything else is refused by the FFI and
///   skipped by the backend with a `tracing::warn!`. Repeat the first point at
///   the end to close the outline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
#[non_exhaustive]
pub enum ColliderShape2D {
    Circle { radius: f32 },
    Box { half_extents: Vector2 },
    Capsule { half_height: f32, radius: f32 },
    Polygon { vertices: Vec<Vector2> },
    Edge { points: Vec<Vector2> },
}

/// A unit square, the shape a collider starts with.
impl Default for ColliderShape2D {
    fn default() -> Self {
        Self::Box {
            half_extents: Vector2::splat(0.5),
        }
    }
}

#[cfg(test)]
#[path = "../tests/components/collider/mod.rs"]
mod tests;
