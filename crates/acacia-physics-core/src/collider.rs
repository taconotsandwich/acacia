//! Shared collider component across 2D and 3D physics.

use acacia_core::CombineMode;
use acacia_ecs::CollisionFilter;
use acacia_ecs::component::{Component, ComponentClone, EnableableComponent};
use serde::{Deserialize, Serialize};

use crate::engine::{self, CheckShape};
use crate::material::PhysicsMaterial;
use crate::math::PhysicsVector;

/// Why a `Collider2D` or `Collider3D` setter or script call was refused.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
#[non_exhaustive]
pub enum ColliderError {
    /// The named field of the shape is out of its range.
    #[error("the collider shape is refused: {0}")]
    InvalidShape(&'static str),
    #[error("friction must be between 0 and 1, got {0}")]
    InvalidFriction(f32),
    #[error("restitution must be between 0 and 1, got {0}")]
    InvalidRestitution(f32),
    #[error("offset must contain only finite values")]
    InvalidOffset,
    #[error("density must be finite and positive, got {0}")]
    InvalidDensity(f32),
    #[error("contact_skin must be finite and non-negative, got {0}")]
    InvalidContactSkin(f32),
    /// The node is dead or has no collider.
    #[error("the node is dead or has no collider")]
    MissingCollider,
}

/// Collider component: one dimension-specific shape `S` plus the trigger
/// flag, surface material, collision filter, offset, density and contact skin
/// every shape shares.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    default,
    bound(
        serialize = "V: Serialize, S: Serialize",
        deserialize = "V: Deserialize<'de>, S: Deserialize<'de> + Default"
    )
)]
pub struct Collider<V: PhysicsVector, S> {
    pub(crate) shape: S,
    is_trigger: bool,
    pub(crate) friction: f32,
    pub(crate) restitution: f32,
    friction_combine: CombineMode,
    restitution_combine: CombineMode,
    filter: CollisionFilter,
    offset: V,
    density: f32,
    contact_skin: f32,
}

impl<V: PhysicsVector, S: Default> Default for Collider<V, S> {
    fn default() -> Self {
        let material = PhysicsMaterial::default();
        Self {
            shape: S::default(),
            is_trigger: false,
            friction: material.friction,
            restitution: material.restitution,
            friction_combine: material.friction_combine,
            restitution_combine: material.restitution_combine,
            filter: CollisionFilter::default(),
            offset: V::ZERO,
            density: 1.0,
            contact_skin: 0.0,
        }
    }
}

impl<V: PhysicsVector, S: CheckShape> Collider<V, S> {
    pub fn set_shape(&mut self, value: S) -> Result<(), ColliderError> {
        value.check_shape()?;
        self.shape = value;
        Ok(())
    }

    pub fn with_shape(mut self, value: S) -> Result<Self, ColliderError> {
        self.set_shape(value)?;
        Ok(self)
    }
}

impl<V: PhysicsVector, S> Collider<V, S> {
    pub fn shape(&self) -> &S {
        &self.shape
    }

    pub fn is_trigger(&self) -> bool {
        self.is_trigger
    }

    pub fn set_is_trigger(&mut self, value: bool) {
        self.is_trigger = value;
    }

    pub fn with_is_trigger(mut self, value: bool) -> Self {
        self.is_trigger = value;
        self
    }

    pub fn friction(&self) -> f32 {
        self.friction
    }

    pub fn set_friction(&mut self, value: f32) -> Result<(), ColliderError> {
        self.friction = engine::check_friction(value)?;
        Ok(())
    }

    pub fn with_friction(mut self, value: f32) -> Result<Self, ColliderError> {
        self.set_friction(value)?;
        Ok(self)
    }

    pub fn restitution(&self) -> f32 {
        self.restitution
    }

    pub fn set_restitution(&mut self, value: f32) -> Result<(), ColliderError> {
        self.restitution = engine::check_restitution(value)?;
        Ok(())
    }

    pub fn with_restitution(mut self, value: f32) -> Result<Self, ColliderError> {
        self.set_restitution(value)?;
        Ok(self)
    }

    pub fn friction_combine(&self) -> CombineMode {
        self.friction_combine
    }

    pub fn set_friction_combine(&mut self, value: CombineMode) {
        self.friction_combine = value;
    }

    pub fn with_friction_combine(mut self, value: CombineMode) -> Self {
        self.friction_combine = value;
        self
    }

    pub fn restitution_combine(&self) -> CombineMode {
        self.restitution_combine
    }

    pub fn set_restitution_combine(&mut self, value: CombineMode) {
        self.restitution_combine = value;
    }

    pub fn with_restitution_combine(mut self, value: CombineMode) -> Self {
        self.restitution_combine = value;
        self
    }

    pub fn filter(&self) -> CollisionFilter {
        self.filter
    }

    pub fn set_filter(&mut self, value: CollisionFilter) {
        self.filter = value;
    }

    pub fn with_filter(mut self, value: CollisionFilter) -> Self {
        self.filter = value;
        self
    }

    pub fn offset(&self) -> V {
        self.offset
    }

    pub fn set_offset(&mut self, value: V) -> Result<(), ColliderError> {
        self.offset = engine::check_offset(value)?;
        Ok(())
    }

    pub fn with_offset(mut self, value: V) -> Result<Self, ColliderError> {
        self.set_offset(value)?;
        Ok(self)
    }

    pub fn density(&self) -> f32 {
        self.density
    }

    pub fn set_density(&mut self, value: f32) -> Result<(), ColliderError> {
        self.density = engine::check_density(value)?;
        Ok(())
    }

    pub fn with_density(mut self, value: f32) -> Result<Self, ColliderError> {
        self.set_density(value)?;
        Ok(self)
    }

    pub fn contact_skin(&self) -> f32 {
        self.contact_skin
    }

    pub fn set_contact_skin(&mut self, value: f32) -> Result<(), ColliderError> {
        self.contact_skin = engine::check_contact_skin(value)?;
        Ok(())
    }

    pub fn with_contact_skin(mut self, value: f32) -> Result<Self, ColliderError> {
        self.set_contact_skin(value)?;
        Ok(self)
    }
}

impl<V: PhysicsVector, S> Collider<V, S> {
    /// Take every setting of `source` but its shape.
    pub(crate) fn copy_surface(&mut self, source: &Self) {
        self.is_trigger = source.is_trigger;
        self.friction = source.friction;
        self.restitution = source.restitution;
        self.friction_combine = source.friction_combine;
        self.restitution_combine = source.restitution_combine;
        self.filter = source.filter;
        self.offset = source.offset;
        self.density = source.density;
        self.contact_skin = source.contact_skin;
    }
}

impl<V: PhysicsVector, S: Clone + Send + Sync + 'static> Component for Collider<V, S> {
    const ENABLEABLE: bool = true;

    const CLONE: ComponentClone<Self> = ComponentClone::copy();

    fn name() -> &'static str {
        V::COLLIDER_NAME
    }
}

impl<V: PhysicsVector, S: Clone + Send + Sync + 'static> EnableableComponent for Collider<V, S> {}
