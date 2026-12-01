use acacia_ecs::Component;
use glam::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Component)]
#[serde(tag = "type")]
#[component(enableable)]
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

impl Collider3D {
    pub fn sphere(radius: f32) -> Self {
        Self::Sphere { radius }
    }

    pub fn cuboid(half_extents: Vec3) -> Self {
        Self::Box { half_extents }
    }

    pub fn capsule(half_height: f32, radius: f32) -> Self {
        Self::Capsule { half_height, radius }
    }

    pub fn cylinder(half_height: f32, radius: f32) -> Self {
        Self::Cylinder { half_height, radius }
    }

    pub fn cone(half_height: f32, radius: f32) -> Self {
        Self::Cone { half_height, radius }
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

pub type ColliderProps3D = acacia_physics_core::ColliderProps<Vec3>;

#[cfg(test)]
#[path = "../tests/components/collider/mod.rs"]
mod tests;
