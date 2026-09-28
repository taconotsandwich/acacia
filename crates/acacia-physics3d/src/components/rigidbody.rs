use acacia_ecs::Component;
use glam::BVec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum BodyType3D {
    #[default]
    Dynamic,
    Kinematic,
    Static,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Component)]
pub struct Rigidbody3D {
    pub body_type: BodyType3D,
    pub gravity_scale: f32,
    pub linear_damping: f32,
    pub angular_damping: f32,
    pub freeze_rotation: BVec3,
    pub freeze_position: BVec3,
    pub ccd_enabled: bool,
    pub mass_override: Option<f32>,
}

impl Default for Rigidbody3D {
    fn default() -> Self {
        Self {
            body_type: BodyType3D::Dynamic,
            gravity_scale: 1.0,
            linear_damping: 0.0,
            angular_damping: 0.05,
            freeze_rotation: BVec3::FALSE,
            freeze_position: BVec3::FALSE,
            ccd_enabled: false,
            mass_override: None,
        }
    }
}

#[cfg(test)]
#[path = "../tests/components/rigidbody/mod.rs"]
mod tests;

impl acacia_ecs::EnableableComponent for Rigidbody3D {}
