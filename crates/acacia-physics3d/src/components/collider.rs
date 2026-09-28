use acacia_ecs::Component;
use glam::Vec3;
use serde::{Deserialize, Serialize};

use super::material::PhysicsMaterial3D;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Collider3D {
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
    TriMesh {
        vertices: Vec<Vec3>,
        indices: Vec<[u32; 3]>,
    },
    Heightfield {
        heights: Vec<Vec<f32>>,
        scale: Vec3,
    },
}

impl Component for Collider3D {
    fn name() -> &'static str {
        "Collider3D"
    }
}

impl Collider3D {
    pub fn sphere(radius: f32) -> Self {
        Self::Sphere { radius }
    }

    pub fn cuboid(half_extents: Vec3) -> Self {
        Self::Box { half_extents }
    }

    pub fn capsule(half_height: f32, radius: f32) -> Self {
        Self::Capsule {
            half_height,
            radius,
        }
    }

    pub fn cylinder(half_height: f32, radius: f32) -> Self {
        Self::Cylinder {
            half_height,
            radius,
        }
    }

    pub fn cone(half_height: f32, radius: f32) -> Self {
        Self::Cone {
            half_height,
            radius,
        }
    }

    pub fn convex_hull(points: Vec<Vec3>) -> Self {
        Self::ConvexHull { points }
    }

    pub fn trimesh(vertices: Vec<Vec3>, indices: Vec<[u32; 3]>) -> Self {
        Self::TriMesh { vertices, indices }
    }

    pub fn heightfield(heights: Vec<Vec<f32>>, scale: Vec3) -> Self {
        Self::Heightfield { heights, scale }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColliderProps3D {
    #[serde(default)]
    pub filter: acacia_ecs::CollisionFilter,
    pub offset: Vec3,
    pub is_trigger: bool,
    pub material: PhysicsMaterial3D,
    pub density: f32,
    pub contact_skin: f32,
}

impl Component for ColliderProps3D {
    fn name() -> &'static str {
        "ColliderProps3D"
    }
}

impl Default for ColliderProps3D {
    fn default() -> Self {
        Self {
            filter: acacia_ecs::CollisionFilter::default(),
            offset: Vec3::ZERO,
            is_trigger: false,
            material: PhysicsMaterial3D::default(),
            density: 1.0,
            contact_skin: 0.0,
        }
    }
}

#[cfg(test)]
#[path = "../tests/components/collider/mod.rs"]
mod tests;

impl acacia_ecs::EnableableComponent for Collider3D {}
