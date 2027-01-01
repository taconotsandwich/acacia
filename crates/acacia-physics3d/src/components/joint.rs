use acacia_core::Vector3;
use acacia_physics_core::engine::{CheckJointKind, check_limits, check_motor, is_non_negative, kind_field};
use acacia_physics_core::{Joint, JointError, JointMotor, joint_serde};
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
    #[non_exhaustive]
    Revolute {
        #[serde(default = "default_axis", deserialize_with = "joint_serde::axis")]
        axis: Vector3,
        #[serde(default, with = "joint_serde::limits")]
        limits: Option<(f32, f32)>,
        #[serde(default)]
        motor: Option<JointMotor>,
    },
    #[non_exhaustive]
    Prismatic {
        #[serde(default = "default_axis", deserialize_with = "joint_serde::axis")]
        axis: Vector3,
        #[serde(default, with = "joint_serde::limits")]
        limits: Option<(f32, f32)>,
        #[serde(default)]
        motor: Option<JointMotor>,
    },
    #[non_exhaustive]
    Spherical {
        #[serde(default, deserialize_with = "joint_serde::optional_non_negative")]
        swing_limit: Option<f32>,
        #[serde(default, with = "joint_serde::limits")]
        twist_limits: Option<(f32, f32)>,
    },
    #[non_exhaustive]
    Rope {
        #[serde(default, deserialize_with = "joint_serde::non_negative")]
        min_distance: f32,
        #[serde(
            default = "joint_serde::default_distance",
            deserialize_with = "joint_serde::non_negative"
        )]
        max_distance: f32,
    },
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

impl JointKind3D {
    /// A hinge about `axis`, within `limits` in radians and driven by `motor`.
    pub fn revolute(axis: Vector3, limits: Option<(f32, f32)>, motor: Option<JointMotor>) -> Self {
        Self::Revolute { axis, limits, motor }
    }

    /// A slider along `axis`, within `limits` and driven by `motor`.
    pub fn prismatic(axis: Vector3, limits: Option<(f32, f32)>, motor: Option<JointMotor>) -> Self {
        Self::Prismatic { axis, limits, motor }
    }

    /// A ball and socket, within a swing cone of `swing_limit` radians and
    /// `twist_limits` about the axis.
    pub fn spherical(swing_limit: Option<f32>, twist_limits: Option<(f32, f32)>) -> Self {
        Self::Spherical {
            swing_limit,
            twist_limits,
        }
    }

    /// Anchors between `min_distance` and `max_distance` apart.
    pub fn rope(min_distance: f32, max_distance: f32) -> Self {
        Self::Rope {
            min_distance,
            max_distance,
        }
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

impl CheckJointKind for JointKind3D {
    fn check_kind(&self) -> Result<(), JointError> {
        match self {
            Self::Fixed => Ok(()),
            Self::Revolute { axis, limits, motor } | Self::Prismatic { axis, limits, motor } => {
                check_axis(*axis)?;
                check_limits(*limits)?;
                check_motor(motor.as_ref())
            }
            Self::Spherical {
                swing_limit,
                twist_limits,
            } => {
                kind_field(
                    swing_limit.is_none_or(is_non_negative),
                    "swing_limit must be finite and non-negative",
                )?;
                check_limits(*twist_limits)
            }
            Self::Rope {
                min_distance,
                max_distance,
            } => kind_field(
                is_non_negative(*min_distance) && is_non_negative(*max_distance) && min_distance <= max_distance,
                "distances must be finite and non-negative, the minimum not above the maximum",
            ),
            Self::Spring {
                rest_length,
                stiffness,
                damping,
            } => kind_field(
                is_non_negative(*rest_length) && is_non_negative(*stiffness) && is_non_negative(*damping),
                "rest_length, stiffness and damping must be finite and non-negative",
            ),
        }
    }
}

/// The joint axis rule: finite, and long enough to have a direction.
fn check_axis(axis: Vector3) -> Result<(), JointError> {
    kind_field(
        axis.is_finite() && axis.length_squared().is_finite() && axis.length_squared() > 0.0,
        "axis must be finite and must not be zero",
    )
}

#[cfg(test)]
#[path = "../tests/components/joint/mod.rs"]
mod tests;
