//! `Rigidbody2D` and supporting component / value types.

use acacia_core::{BVec2, BodyType, Vector2};
use acacia_ecs::Component;
use acacia_physics_core::RigidbodyError;
use serde::{Deserialize, Serialize};

use crate::engine;

/// Multi-world physics registry key. Default `WorldId2D(0)` is the engine's
/// implicit world. Worlds are kept, stepped and published in id order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WorldId2D(pub u32);

/// Per-body render-rate interpolation toggle. Default `None` keeps the
/// standard behavior; `Interpolate` causes writeback to additionally publish the
/// previous frame's `WorldTransform2D` into `PrevWorldTransform2D` so the
/// renderer can lerp between ticks. Two variants intentionally — Unity's
/// `Extrapolate` is omitted because it overshoots collisions.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum Interpolation {
    #[default]
    None,
    Interpolate,
}

/// Acacia 2D rigid body component, with three extension fields
/// (`world`, `interpolation`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, Component)]
#[serde(default)]
#[component(enableable)]
pub struct Rigidbody2D {
    body_type: BodyType,
    pub(crate) gravity_scale: f32,
    pub(crate) linear_damping: f32,
    pub(crate) angular_damping: f32,
    freeze_rotation: bool,
    freeze_position: BVec2,
    /// Enable continuous-collision detection on this body to prevent
    /// tunneling at high speed.
    ccd_enabled: bool,
    pub(crate) mass_override: Option<f32>,
    /// Which physics world this body lives in. Default `WorldId2D(0)`.
    #[serde(rename = "world")]
    world_id: WorldId2D,
    /// Render-rate interpolation mode. Default `None`.
    interpolation: Interpolation,
}

impl Rigidbody2D {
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

    pub fn freeze_rotation(&self) -> bool {
        self.freeze_rotation
    }

    pub fn set_freeze_rotation(&mut self, value: bool) {
        self.freeze_rotation = value;
    }

    pub fn with_freeze_rotation(mut self, value: bool) -> Self {
        self.freeze_rotation = value;
        self
    }

    pub fn freeze_position(&self) -> BVec2 {
        self.freeze_position
    }

    pub fn set_freeze_position(&mut self, value: BVec2) {
        self.freeze_position = value;
    }

    pub fn with_freeze_position(mut self, value: BVec2) -> Self {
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

    pub fn world_id(&self) -> u32 {
        self.world_id.0
    }

    pub fn set_world_id(&mut self, value: u32) {
        self.world_id = WorldId2D(value);
    }

    pub fn with_world_id(mut self, value: u32) -> Self {
        self.world_id = WorldId2D(value);
        self
    }

    pub fn interpolation(&self) -> Interpolation {
        self.interpolation
    }

    pub fn set_interpolation(&mut self, value: Interpolation) {
        self.interpolation = value;
    }

    pub fn with_interpolation(mut self, value: Interpolation) -> Self {
        self.interpolation = value;
        self
    }
}

impl Default for Rigidbody2D {
    fn default() -> Self {
        Self {
            body_type: BodyType::Dynamic,
            gravity_scale: 1.0,
            linear_damping: 0.0,
            angular_damping: 0.05,
            freeze_rotation: false,
            freeze_position: BVec2::FALSE,
            ccd_enabled: false,
            mass_override: None,
            world_id: WorldId2D(0),
            interpolation: Interpolation::None,
        }
    }
}

/// Shadow component holding the previous frame's `WorldTransform2D` for an
/// entity with a `Rigidbody2D`. Inserted unconditionally by sync. The renderer
/// reads this only when the body's `interpolation` is `Interpolate`.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize, Component)]
pub struct PrevWorldTransform2D {
    pub position: Vector2,
    pub rotation: f32,
    pub scale: Vector2,
}

#[cfg(feature = "native-scripts")]
mod script_world;

#[cfg(test)]
#[path = "../tests/components/rigidbody/mod.rs"]
mod tests;
