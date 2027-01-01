use acacia_core::Vector3;
use acacia_physics_core::{Joint, JointMotor, joint_serde};
use serde::{Deserialize, Serialize};

/// The axis of a stored joint that names none.
pub const DEFAULT_JOINT_AXIS: Vector3 = Vector3::UNIT_Y;

const fn default_axis() -> Vector3 {
    DEFAULT_JOINT_AXIS
}

pub type Joint3D = Joint<Vector3, JointKind3D>;

/// What a [`Joint3D`] constrains between its two bodies.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
#[non_exhaustive]
pub enum JointKind3D {
    #[default]
    Fixed,
    Revolute {
        #[serde(default = "default_axis", deserialize_with = "joint_serde::axis")]
        axis: Vector3,
        #[serde(default, with = "joint_serde::limits")]
        limits: Option<(f32, f32)>,
        #[serde(default)]
        motor: Option<JointMotor>,
    },
    Prismatic {
        #[serde(default = "default_axis", deserialize_with = "joint_serde::axis")]
        axis: Vector3,
        #[serde(default, with = "joint_serde::limits")]
        limits: Option<(f32, f32)>,
        #[serde(default)]
        motor: Option<JointMotor>,
    },
    Spherical {
        #[serde(default, deserialize_with = "joint_serde::optional_non_negative")]
        swing_limit: Option<f32>,
        #[serde(default, with = "joint_serde::limits")]
        twist_limits: Option<(f32, f32)>,
    },
    Rope {
        #[serde(default, deserialize_with = "joint_serde::non_negative")]
        min_distance: f32,
        #[serde(
            default = "joint_serde::default_distance",
            deserialize_with = "joint_serde::non_negative"
        )]
        max_distance: f32,
    },
    Spring {
        #[serde(
            default = "joint_serde::default_distance",
            deserialize_with = "joint_serde::non_negative"
        )]
        rest_length: f32,
        #[serde(
            default = "joint_serde::default_spring_stiffness",
            deserialize_with = "joint_serde::non_negative"
        )]
        stiffness: f32,
        #[serde(
            default = "joint_serde::default_spring_damping",
            deserialize_with = "joint_serde::non_negative"
        )]
        damping: f32,
    },
}

#[cfg(test)]
#[path = "../tests/components/joint/mod.rs"]
mod tests;
