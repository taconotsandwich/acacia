use acacia_core::Entity;
use acacia_ecs::Component;
use glam::Vec3;
use serde::{Deserialize, Serialize};

bitflags::bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct JointAxesMask3D: u8 {
        const LIN_X = 0b000001;
        const LIN_Y = 0b000010;
        const LIN_Z = 0b000100;
        const ANG_X = 0b001000;
        const ANG_Y = 0b010000;
        const ANG_Z = 0b100000;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct JointMotor3D {
    pub target_velocity: f32,
    pub target_position: f32,
    pub stiffness: f32,
    pub damping: f32,
    pub max_force: f32,
}

impl Default for JointMotor3D {
    fn default() -> Self {
        Self {
            target_velocity: 0.0,
            target_position: 0.0,
            stiffness: 0.0,
            damping: 0.0,
            max_force: f32::MAX,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub enum JointType3D {
    #[default]
    Fixed,
    Revolute {
        axis: Vec3,
        limits: Option<(f32, f32)>,
        motor: Option<JointMotor3D>,
    },
    Prismatic {
        axis: Vec3,
        limits: Option<(f32, f32)>,
        motor: Option<JointMotor3D>,
    },
    Spherical {
        swing_limit: Option<f32>,
        twist_limits: Option<(f32, f32)>,
    },
    Generic {
        locked_axes: JointAxesMask3D,
        linear_limits: [Option<(f32, f32)>; 3],
        angular_limits: [Option<(f32, f32)>; 3],
        motors: [Option<JointMotor3D>; 6],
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

/// A physics joint connecting two bodies.
///
/// Note: `Entity` does not implement `Serialize`/`Deserialize`, so `Joint3D`
/// does not support serde. Serialization of joints should be done at a higher
/// level by converting Entity handles to stable IDs.
#[derive(Debug, Clone, PartialEq)]
pub struct Joint3D {
    pub body_a: Entity,
    pub body_b: Entity,
    pub joint_type: JointType3D,
    pub anchor_a: Vec3,
    pub anchor_b: Vec3,
    pub break_force: Option<f32>,
    pub break_torque: Option<f32>,
    pub enable_collision: bool,
    /// Set to `true` when the joint exceeds its break force/torque threshold.
    /// A broken joint's Rapier constraint has been removed but the entity remains alive.
    pub broken: bool,
}

impl Component for Joint3D {
    fn name() -> &'static str {
        "Joint3D"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joint_motor_defaults() {
        let motor = JointMotor3D::default();
        assert_eq!(motor.target_velocity, 0.0);
        assert_eq!(motor.target_position, 0.0);
        assert_eq!(motor.stiffness, 0.0);
        assert_eq!(motor.damping, 0.0);
        assert_eq!(motor.max_force, f32::MAX);
    }

    #[test]
    fn joint_type_default_is_fixed() {
        assert_eq!(JointType3D::default(), JointType3D::Fixed);
    }

    #[test]
    fn joint_axes_mask_bitwise() {
        let mask = JointAxesMask3D::LIN_X | JointAxesMask3D::ANG_Z;
        assert!(mask.contains(JointAxesMask3D::LIN_X));
        assert!(mask.contains(JointAxesMask3D::ANG_Z));
        assert!(!mask.contains(JointAxesMask3D::LIN_Y));
    }

    #[test]
    fn joint_component_name() {
        assert_eq!(Joint3D::name(), "Joint3D");
    }
}
