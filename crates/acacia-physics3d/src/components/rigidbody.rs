use acacia_core::BodyType;
use acacia_ecs::Component;
use glam::BVec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Component)]
#[serde(default)]
#[component(enableable)]
pub struct Rigidbody3D {
    body_type: BodyType,
    gravity_scale: f32,
    linear_damping: f32,
    angular_damping: f32,
    freeze_rotation: BVec3,
    freeze_position: BVec3,
    ccd_enabled: bool,
    mass_override: Option<f32>,
}

impl Rigidbody3D {
    pub fn body_type(&self) -> BodyType {
        self.body_type
    }

    pub fn set_body_type(&mut self, value: BodyType) {
        self.body_type = value;
    }

    pub fn with_body_type(mut self, value: BodyType) -> Self {
        self.body_type = value;
        self
    }

    pub fn gravity_scale(&self) -> f32 {
        self.gravity_scale
    }

    pub fn set_gravity_scale(&mut self, value: f32) {
        self.gravity_scale = value;
    }

    pub fn with_gravity_scale(mut self, value: f32) -> Self {
        self.gravity_scale = value;
        self
    }

    pub fn linear_damping(&self) -> f32 {
        self.linear_damping
    }

    pub fn set_linear_damping(&mut self, value: f32) {
        self.linear_damping = value;
    }

    pub fn with_linear_damping(mut self, value: f32) -> Self {
        self.linear_damping = value;
        self
    }

    pub fn angular_damping(&self) -> f32 {
        self.angular_damping
    }

    pub fn set_angular_damping(&mut self, value: f32) {
        self.angular_damping = value;
    }

    pub fn with_angular_damping(mut self, value: f32) -> Self {
        self.angular_damping = value;
        self
    }

    pub fn freeze_rotation(&self) -> BVec3 {
        self.freeze_rotation
    }

    pub fn set_freeze_rotation(&mut self, value: BVec3) {
        self.freeze_rotation = value;
    }

    pub fn with_freeze_rotation(mut self, value: BVec3) -> Self {
        self.freeze_rotation = value;
        self
    }

    pub fn freeze_position(&self) -> BVec3 {
        self.freeze_position
    }

    pub fn set_freeze_position(&mut self, value: BVec3) {
        self.freeze_position = value;
    }

    pub fn with_freeze_position(mut self, value: BVec3) -> Self {
        self.freeze_position = value;
        self
    }

    pub fn ccd_enabled(&self) -> bool {
        self.ccd_enabled
    }

    pub fn set_ccd_enabled(&mut self, value: bool) {
        self.ccd_enabled = value;
    }

    pub fn with_ccd_enabled(mut self, value: bool) -> Self {
        self.ccd_enabled = value;
        self
    }

    pub fn mass_override(&self) -> Option<f32> {
        self.mass_override
    }

    pub fn set_mass_override(&mut self, value: Option<f32>) {
        self.mass_override = value;
    }

    pub fn with_mass_override(mut self, value: Option<f32>) -> Self {
        self.mass_override = value;
        self
    }

    pub(crate) fn field_offsets() -> (usize, usize) {
        (
            core::mem::offset_of!(Self, gravity_scale),
            core::mem::offset_of!(Self, linear_damping),
        )
    }
}

impl Default for Rigidbody3D {
    fn default() -> Self {
        Self {
            body_type: BodyType::Dynamic,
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

#[cfg(feature = "native-scripts")]
mod script_world;

#[cfg(test)]
#[path = "../tests/components/rigidbody/mod.rs"]
mod tests;
