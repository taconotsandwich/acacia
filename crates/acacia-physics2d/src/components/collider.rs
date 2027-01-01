//! `Collider2D` component and its `ColliderShape2D`.

use acacia_core::Vector2;
use acacia_physics_core::engine::{CheckShape, is_non_negative, is_positive, shape_field};
use acacia_physics_core::{ColliderError, PhysicsVector};
use serde::{Deserialize, Serialize};

use crate::engine::is_valid_edge;

/// Fewest vertices a polygon shape needs: one triangle.
const POLYGON_MIN_VERTICES: usize = 3;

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
    #[non_exhaustive]
    Circle { radius: f32 },
    #[non_exhaustive]
    Box { half_extents: Vector2 },
    #[non_exhaustive]
    Capsule { half_height: f32, radius: f32 },
    #[non_exhaustive]
    Polygon { vertices: Vec<Vector2> },
    #[non_exhaustive]
    Edge { points: Vec<Vector2> },
}

impl ColliderShape2D {
    /// A disc of `radius`.
    pub fn circle(radius: f32) -> Self {
        Self::Circle { radius }
    }

    /// A box of `half_extents` along the local axes.
    pub fn box_shape(half_extents: Vector2) -> Self {
        Self::Box { half_extents }
    }

    /// A capsule along the local Y axis: a segment of `half_height` to each side
    /// of the middle, capped by half discs of `radius`.
    pub fn capsule(half_height: f32, radius: f32) -> Self {
        Self::Capsule { half_height, radius }
    }

    /// A solid simple polygon outlined by `vertices`.
    pub fn polygon(vertices: Vec<Vector2>) -> Self {
        Self::Polygon { vertices }
    }

    /// An open chain of segments through `points`.
    pub fn edge(points: Vec<Vector2>) -> Self {
        Self::Edge { points }
    }
}

impl CheckShape for ColliderShape2D {
    fn check_shape(&self) -> Result<(), ColliderError> {
        match self {
            Self::Circle { radius } => shape_field(is_positive(*radius), "radius must be finite and positive"),
            Self::Box { half_extents } => shape_field(
                half_extents.is_all_positive(),
                "half_extents must be finite and positive",
            ),
            Self::Capsule { half_height, radius } => {
                shape_field(
                    is_non_negative(*half_height),
                    "half_height must be finite and non-negative",
                )?;
                shape_field(is_positive(*radius), "radius must be finite and positive")
            }
            Self::Polygon { vertices } => shape_field(
                vertices.len() >= POLYGON_MIN_VERTICES && vertices.iter().all(|vertex| vertex.is_finite()),
                "a polygon needs at least three finite vertices",
            ),
            Self::Edge { points } => shape_field(is_valid_edge(points), "an edge needs at least two finite points"),
        }
    }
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
