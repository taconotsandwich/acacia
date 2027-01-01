//! 2D physics joint configuration matching the 3D joint model where meaningful in 2D.

use acacia_core::Vector2;
use acacia_physics_core::engine::{
    CheckJointKind, check_limits, check_motor, is_non_negative, is_positive, kind_field,
};
use acacia_physics_core::{Joint, JointError, JointMotor, joint_serde};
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
    #[non_exhaustive]
    Revolute {
        #[serde(default, with = "joint_serde::limits")]
        limits: Option<(f32, f32)>,
        #[serde(default)]
        motor: Option<JointMotor>,
    },
    /// A slider: bodies translate along `axis` (in body-local space) and
    /// rotation is locked. Optional linear limits and an optional motor.
    #[non_exhaustive]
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
    #[non_exhaustive]
    Distance {
        #[serde(
            default = "joint_serde::default_distance",
            deserialize_with = "joint_serde::non_negative"
        )]
        max_distance: f32,
    },
    /// A damped spring between two anchors with a configurable rest length.
    #[non_exhaustive]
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

impl JointKind2D {
    /// A hinge, within `limits` in radians and driven by `motor`.
    pub fn revolute(limits: Option<(f32, f32)>, motor: Option<JointMotor>) -> Self {
        Self::Revolute { limits, motor }
    }

    /// A slider along `axis`, within `limits` and driven by `motor`.
    pub fn prismatic(axis: Vector2, limits: Option<(f32, f32)>, motor: Option<JointMotor>) -> Self {
        Self::Prismatic { axis, limits, motor }
    }

    /// Anchors at most `max_distance` apart.
    pub fn distance(max_distance: f32) -> Self {
        Self::Distance { max_distance }
    }

    /// A damped spring that rests at `rest_length`.
    pub fn spring(rest_length: f32, stiffness: f32, damping: f32) -> Self {
        Self::Spring {
            rest_length,
            stiffness,
            damping,
        }
    }
}

impl CheckJointKind for JointKind2D {
    fn check_kind(&self) -> Result<(), JointError> {
        match self {
            Self::Fixed => Ok(()),
            Self::Revolute { limits, motor } => {
                check_limits(*limits)?;
                check_motor(motor.as_ref())
            }
            Self::Prismatic { axis, limits, motor } => {
                check_axis(*axis)?;
                check_limits(*limits)?;
                check_motor(motor.as_ref())
            }
            Self::Distance { max_distance } => {
                kind_field(is_positive(*max_distance), "max_distance must be finite and positive")
            }
            Self::Spring {
                rest_length,
                stiffness,
                damping,
            } => {
                kind_field(is_positive(*rest_length), "rest_length must be finite and positive")?;
                kind_field(
                    is_non_negative(*stiffness) && is_non_negative(*damping),
                    "stiffness and damping must be finite and non-negative",
                )
            }
        }
    }
}

/// The joint axis rule: finite, and long enough to have a direction.
fn check_axis(axis: Vector2) -> Result<(), JointError> {
    kind_field(
        axis.is_finite() && axis.length_squared().is_finite() && axis.length_squared() > 0.0,
        "axis must be finite and must not be zero",
    )
}

#[cfg(test)]
#[path = "../tests/components/joint/mod.rs"]
mod tests;
