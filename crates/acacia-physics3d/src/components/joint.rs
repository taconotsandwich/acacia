use acacia_physics_core::{Joint, JointMotor};
use glam::Vec3;
use serde::{Deserialize, Serialize};

pub type Joint3D = Joint<Vec3, JointType3D>;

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

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub enum JointType3D {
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
    Generic {
        locked_axes: JointAxesMask3D,
        linear_limits: [Option<(f32, f32)>; 3],
        angular_limits: [Option<(f32, f32)>; 3],
        motors: [Option<JointMotor>; 6],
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
