use acacia_core::Vector3;
use acacia_physics_core::engine::{CheckShape, is_non_negative, is_positive, shape_field};
use acacia_physics_core::{ColliderError, PhysicsVector};
use serde::{Deserialize, Serialize};

/// The shape of a [`Collider3D`]; physics queries take the same shapes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
#[non_exhaustive]
pub enum ColliderShape3D {
    #[non_exhaustive]
    Sphere { radius: f32 },
    #[non_exhaustive]
    Box { half_extents: Vector3 },
    #[non_exhaustive]
    Capsule { half_height: f32, radius: f32 },
    #[non_exhaustive]
    Cylinder { half_height: f32, radius: f32 },
    #[non_exhaustive]
    Cone { half_height: f32, radius: f32 },
    #[non_exhaustive]
    ConvexHull { points: Vec<Vector3> },
    #[non_exhaustive]
    Mesh {
        vertices: Vec<Vector3>,
        indices: Vec<[u32; 3]>,
    },
    #[non_exhaustive]
    Heightfield { heights: Vec<Vec<f32>>, scale: Vector3 },
}

impl ColliderShape3D {
    /// A ball of `radius`.
    pub fn sphere(radius: f32) -> Self {
        Self::Sphere { radius }
    }

    /// A box of `half_extents` along the local axes.
    pub fn box_shape(half_extents: Vector3) -> Self {
        Self::Box { half_extents }
    }

    /// A capsule along the local Y axis: a segment of `half_height` to each side
    /// of the middle, capped by half balls of `radius`.
    pub fn capsule(half_height: f32, radius: f32) -> Self {
        Self::Capsule { half_height, radius }
    }

    /// A cylinder along the local Y axis.
    pub fn cylinder(half_height: f32, radius: f32) -> Self {
        Self::Cylinder { half_height, radius }
    }

    /// A cone along the local Y axis, its tip up.
    pub fn cone(half_height: f32, radius: f32) -> Self {
        Self::Cone { half_height, radius }
    }

    /// The convex hull of `points`.
    pub fn convex_hull(points: Vec<Vector3>) -> Self {
        Self::ConvexHull { points }
    }

    /// The triangles that `indices` picks from `vertices`.
    pub fn mesh(vertices: Vec<Vector3>, indices: Vec<[u32; 3]>) -> Self {
        Self::Mesh { vertices, indices }
    }

    /// A grid of `heights`, rows along Z and columns along X, stretched by
    /// `scale`.
    pub fn heightfield(heights: Vec<Vec<f32>>, scale: Vector3) -> Self {
        Self::Heightfield { heights, scale }
    }
}

impl CheckShape for ColliderShape3D {
    fn check_shape(&self) -> Result<(), ColliderError> {
        match self {
            Self::Sphere { radius } => shape_field(is_positive(*radius), "radius must be finite and positive"),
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
            Self::Cylinder { half_height, radius } | Self::Cone { half_height, radius } => {
                shape_field(is_positive(*half_height), "half_height must be finite and positive")?;
                shape_field(is_positive(*radius), "radius must be finite and positive")
            }
            Self::ConvexHull { points } => check_points(points, "a convex hull needs finite points, at least one"),
            Self::Mesh { vertices, indices } => {
                check_points(vertices, "a mesh needs finite vertices, at least one")?;
                shape_field(
                    !indices.is_empty() && indices.iter().flatten().all(|index| (*index as usize) < vertices.len()),
                    "a mesh needs at least one triangle, its indices within the vertices",
                )
            }
            Self::Heightfield { heights, scale } => {
                let columns = heights.first().map_or(0, Vec::len);
                shape_field(
                    columns > 0 && heights.iter().all(|row| row.len() == columns),
                    "a heightfield needs at least one row and one column, every row as long",
                )?;
                shape_field(
                    heights.iter().flatten().all(|height| height.is_finite()),
                    "heights must be finite",
                )?;
                shape_field(scale.is_all_positive(), "scale must be finite and positive")
            }
        }
    }
}

fn check_points(points: &[Vector3], rule: &'static str) -> Result<(), ColliderError> {
    shape_field(!points.is_empty() && points.iter().all(|point| point.is_finite()), rule)
}

/// A unit cube, the shape a collider starts with.
impl Default for ColliderShape3D {
    fn default() -> Self {
        Self::Box {
            half_extents: Vector3::splat(0.5),
        }
    }
}

pub type Collider3D = acacia_physics_core::Collider<Vector3, ColliderShape3D>;

#[cfg(test)]
#[path = "../tests/components/collider/mod.rs"]
mod tests;
