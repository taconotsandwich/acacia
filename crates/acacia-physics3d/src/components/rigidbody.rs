use acacia_core::{BVec3, BodyType};
use acacia_ecs::Component;
use acacia_physics_core::RigidbodyError;
use serde::{Deserialize, Serialize};

use crate::engine;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Component)]
#[serde(default)]
#[component(enableable)]
pub struct Rigidbody3D {
    body_type: BodyType,
    pub(crate) gravity_scale: f32,
    pub(crate) linear_damping: f32,
    pub(crate) angular_damping: f32,
    freeze_rotation: BVec3,
    freeze_position: BVec3,
    ccd_enabled: bool,
    pub(crate) mass_override: Option<f32>,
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

    /// Refuses a value unless it is finite and not negative.
    pub fn set_gravity_scale(&mut self, value: f32) -> Result<(), RigidbodyError> {
        self.gravity_scale = engine::check_set_gravity_scale(self, value)?;
        Ok(())
    }

    /// Refuses what [`Self::set_gravity_scale`] refuses.
    pub fn with_gravity_scale(mut self, value: f32) -> Result<Self, RigidbodyError> {
        self.set_gravity_scale(value)?;
        Ok(self)
    }

    pub fn linear_damping(&self) -> f32 {
        self.linear_damping
    }

    /// Refuses a value unless it is finite and not negative.
    pub fn set_linear_damping(&mut self, value: f32) -> Result<(), RigidbodyError> {
        self.linear_damping = engine::check_set_linear_damping(self, value)?;
        Ok(())
    }

    /// Refuses what [`Self::set_linear_damping`] refuses.
    pub fn with_linear_damping(mut self, value: f32) -> Result<Self, RigidbodyError> {
        self.set_linear_damping(value)?;
        Ok(self)
    }

    pub fn angular_damping(&self) -> f32 {
        self.angular_damping
    }

    /// Refuses a value unless it is finite and not negative.
    pub fn set_angular_damping(&mut self, value: f32) -> Result<(), RigidbodyError> {
        self.angular_damping = engine::check_set_angular_damping(self, value)?;
        Ok(())
    }

    /// Refuses what [`Self::set_angular_damping`] refuses.
    pub fn with_angular_damping(mut self, value: f32) -> Result<Self, RigidbodyError> {
        self.set_angular_damping(value)?;
        Ok(self)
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

    /// Refuses a value unless it is finite and positive, or `None`.
    pub fn set_mass_override(&mut self, value: Option<f32>) -> Result<(), RigidbodyError> {
        self.mass_override = engine::check_set_mass_override(self, value)?;
        Ok(())
    }

    /// Refuses what [`Self::set_mass_override`] refuses.
    pub fn with_mass_override(mut self, value: Option<f32>) -> Result<Self, RigidbodyError> {
        self.set_mass_override(value)?;
        Ok(self)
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
