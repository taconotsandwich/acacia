//! 2D physics joint configuration matching the 3D joint model where meaningful in 2D.

use acacia_core::Vector2;
use acacia_physics_core::{Joint, JointMotor, joint_serde};
use serde::{Deserialize, Serialize};

/// The axis of a stored joint that names none.
pub const DEFAULT_JOINT_AXIS: Vector2 = Vector2::UNIT_X;

const fn default_axis() -> Vector2 {
    DEFAULT_JOINT_AXIS
}

pub type Joint2D = Joint<Vector2, JointKind2D>;

/// What a [`Joint2D`] constrains between its two bodies. Mirrors the 3D
/// `JointKind3D` minus `Spherical`, which is not meaningful in 2D.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind")]
#[non_exhaustive]
pub enum JointKind2D {
    /// Locks all relative translation and rotation between two bodies.
    #[default]
    Fixed,
    /// A hinge: bodies are pinned at the anchors and may rotate freely about
    /// the implicit Z axis. Optional angular limits and an optional motor that
    /// drives the relative angle.
    Revolute {
        #[serde(default, with = "joint_serde::limits")]
        limits: Option<(f32, f32)>,
        #[serde(default)]
        motor: Option<JointMotor>,
    },
    /// A slider: bodies translate along `axis` (in body-local space) and
    /// rotation is locked. Optional linear limits and an optional motor.
    Prismatic {
        #[serde(default = "default_axis", deserialize_with = "joint_serde::axis")]
        axis: Vector2,
        #[serde(default, with = "joint_serde::limits")]
        limits: Option<(f32, f32)>,
        #[serde(default)]
        motor: Option<JointMotor>,
    },
    /// A maximum-distance constraint: enforces `distance <= max_distance` but
    /// allows free motion within that radius.
    Distance {
        #[serde(
            default = "joint_serde::default_distance",
            deserialize_with = "joint_serde::non_negative"
        )]
        max_distance: f32,
    },
    /// A damped spring between two anchors with a configurable rest length.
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
