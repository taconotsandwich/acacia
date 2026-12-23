use glam::Vec3;
use serde::{Deserialize, Serialize};

/// The shape of a [`Collider3D`]; physics queries take the same shapes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
#[non_exhaustive]
pub enum ColliderShape3D {
    Sphere {
        radius: f32,
    },
    Box {
        half_extents: Vec3,
    },
    Capsule {
        half_height: f32,
        radius: f32,
    },
    Cylinder {
        half_height: f32,
        radius: f32,
    },
    Cone {
        half_height: f32,
        radius: f32,
    },
    ConvexHull {
        points: Vec<Vec3>,
    },
    Mesh {
        vertices: Vec<Vec3>,
        indices: Vec<[u32; 3]>,
    },
    Heightfield {
        heights: Vec<Vec<f32>>,
        scale: Vec3,
    },
}

/// A unit cube, the shape a collider starts with.
impl Default for ColliderShape3D {
    fn default() -> Self {
        Self::Box {
            half_extents: Vec3::splat(0.5),
        }
    }
}

pub type Collider3D = acacia_physics_core::Collider<Vec3, ColliderShape3D>;

#[cfg(test)]
#[path = "../tests/components/collider/mod.rs"]
mod tests;
