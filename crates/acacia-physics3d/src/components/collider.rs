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
pub struct ColliderProps3D {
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
            offset: Vec3::ZERO,
            is_trigger: false,
            material: PhysicsMaterial3D::default(),
            density: 1.0,
            contact_skin: 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collider_sphere() {
        let c = Collider3D::sphere(1.5);
        assert!(matches!(c, Collider3D::Sphere { radius } if (radius - 1.5).abs() < f32::EPSILON));
    }

    #[test]
    fn collider_cuboid() {
        let c = Collider3D::cuboid(Vec3::new(1.0, 2.0, 3.0));
        assert!(
            matches!(c, Collider3D::Box { half_extents } if half_extents == Vec3::new(1.0, 2.0, 3.0))
        );
    }

    #[test]
    fn collider_props_defaults() {
        let props = ColliderProps3D::default();
        assert_eq!(props.offset, Vec3::ZERO);
        assert!(!props.is_trigger);
        assert_eq!(props.material, PhysicsMaterial3D::default());
        assert_eq!(props.density, 1.0);
        assert_eq!(props.contact_skin, 0.0);
    }

    #[test]
    fn collider_serde_round_trip() {
        let c = Collider3D::Capsule {
            half_height: 0.5,
            radius: 0.25,
        };
        let json = serde_json::to_string(&c).unwrap();
        let deserialized: Collider3D = serde_json::from_str(&json).unwrap();
        assert_eq!(c, deserialized);
    }

    #[test]
    fn collider_component_name() {
        assert_eq!(Collider3D::name(), "Collider3D");
    }

    #[test]
    fn collider_props_component_name() {
        assert_eq!(ColliderProps3D::name(), "ColliderProps3D");
    }

    #[test]
    fn collider_trimesh() {
        let verts = vec![Vec3::ZERO, Vec3::X, Vec3::Y];
        let indices = vec![[0, 1, 2]];
        let c = Collider3D::trimesh(verts.clone(), indices.clone());
        assert!(matches!(c, Collider3D::TriMesh { vertices, indices: idx }
            if vertices == verts && idx == indices));
    }

    #[test]
    fn collider_heightfield() {
        let heights = vec![vec![0.0, 1.0], vec![2.0, 3.0]];
        let scale = Vec3::ONE;
        let c = Collider3D::heightfield(heights.clone(), scale);
        assert!(matches!(c, Collider3D::Heightfield { heights: h, scale: s }
                if h == heights && s == scale));
    }

    #[test]
    fn collider_trimesh_serde_round_trip() {
        let c = Collider3D::trimesh(
            vec![
                Vec3::new(1.0, 2.0, 3.0),
                Vec3::new(4.0, 5.0, 6.0),
                Vec3::new(7.0, 8.0, 9.0),
            ],
            vec![[0, 1, 2]],
        );
        let json = serde_json::to_string(&c).unwrap();
        let deserialized: Collider3D = serde_json::from_str(&json).unwrap();
        assert_eq!(c, deserialized);
    }

    #[test]
    fn collider_toml_round_trip() {
        let cases = vec![
            Collider3D::sphere(1.0),
            Collider3D::cuboid(Vec3::new(0.5, 1.0, 1.5)),
            Collider3D::capsule(0.5, 0.25),
            Collider3D::cylinder(1.0, 0.5),
            Collider3D::cone(0.75, 0.3),
        ];
        for c in cases {
            let value = acacia_binary::to_value(&c).expect("serialize to toml");
            let back: Collider3D = acacia_binary::from_value(value).expect("deserialize from toml");
            assert_eq!(c, back);
        }
    }

    #[test]
    fn collider_heightfield_serde_round_trip() {
        let c = Collider3D::heightfield(
            vec![vec![0.0, 1.0, 2.0], vec![3.0, 4.0, 5.0]],
            Vec3::new(10.0, 1.0, 10.0),
        );
        let json = serde_json::to_string(&c).unwrap();
        let deserialized: Collider3D = serde_json::from_str(&json).unwrap();
        assert_eq!(c, deserialized);
    }
}
