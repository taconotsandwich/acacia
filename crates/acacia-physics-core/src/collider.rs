//! Shared collider component across 2D and 3D physics.

use acacia_core::CombineMode;
use acacia_ecs::CollisionFilter;
use acacia_ecs::component::{Component, ComponentClone, EnableableComponent};
use serde::{Deserialize, Serialize};

use crate::material::PhysicsMaterial;
use crate::math::PhysicsVector;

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
    shape: S,
    is_trigger: bool,
    friction: f32,
    restitution: f32,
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

impl<V: PhysicsVector, S> Collider<V, S> {
    pub fn shape(&self) -> &S {
        &self.shape
    }

    pub fn set_shape(&mut self, value: S) {
        self.shape = value;
    }

    pub fn with_shape(mut self, value: S) -> Self {
        self.shape = value;
        self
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

    pub fn set_friction(&mut self, value: f32) {
        self.friction = value;
    }

    pub fn with_friction(mut self, value: f32) -> Self {
        self.friction = value;
        self
    }

    pub fn restitution(&self) -> f32 {
        self.restitution
    }

    pub fn set_restitution(&mut self, value: f32) {
        self.restitution = value;
    }

    pub fn with_restitution(mut self, value: f32) -> Self {
        self.restitution = value;
        self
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

    pub fn set_offset(&mut self, value: V) {
        self.offset = value;
    }

    pub fn with_offset(mut self, value: V) -> Self {
        self.offset = value;
        self
    }

    pub fn density(&self) -> f32 {
        self.density
    }

    pub fn set_density(&mut self, value: f32) {
        self.density = value;
    }

    pub fn with_density(mut self, value: f32) -> Self {
        self.density = value;
        self
    }

    pub fn contact_skin(&self) -> f32 {
        self.contact_skin
    }

    pub fn set_contact_skin(&mut self, value: f32) {
        self.contact_skin = value;
    }

    pub fn with_contact_skin(mut self, value: f32) -> Self {
        self.contact_skin = value;
        self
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
