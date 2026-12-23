use acacia_physics_core::{Joint, JointMotor};
use glam::Vec3;
use serde::{Deserialize, Serialize};

pub type Joint3D = Joint<Vec3, JointKind3D>;

/// What a [`Joint3D`] constrains between its two bodies.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum JointKind3D {
    #[default]
    Fixed,
    Revolute {
        axis: Vec3,
        limits: Option<(f32, f32)>,
        motor: Option<JointMotor>,
    },
    Prismatic {
        axis: Vec3,
        limits: Option<(f32, f32)>,
        motor: Option<JointMotor>,
    },
    Spherical {
        swing_limit: Option<f32>,
        twist_limits: Option<(f32, f32)>,
    },
    Rope {
        min_distance: f32,
        max_distance: f32,
    },
    Spring {
        rest_length: f32,
        stiffness: f32,
        damping: f32,
    },
}

#[cfg(test)]
#[path = "../tests/components/joint/mod.rs"]
mod tests;
