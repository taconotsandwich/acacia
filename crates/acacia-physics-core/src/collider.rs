//! Shared collider companion properties across 2D and 3D physics.

use acacia_ecs::{CollisionFilter, Component, ComponentClone};
use serde::{Deserialize, Serialize};

use crate::material::PhysicsMaterial;
use crate::math::PhysicsVector;

/// Per-collider offset, trigger state, surface material, density, and contact skin.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, bound(serialize = "V: Serialize", deserialize = "V: Deserialize<'de>"))]
pub struct ColliderProps<V: PhysicsVector> {
    #[serde(default)]
    pub filter: CollisionFilter,
    pub offset: V,
    pub is_trigger: bool,
    pub material: PhysicsMaterial,
    pub density: f32,
    pub contact_skin: f32,
}

impl<V: PhysicsVector> Default for ColliderProps<V> {
    fn default() -> Self {
        Self {
            filter: CollisionFilter::default(),
            offset: V::ZERO,
            is_trigger: false,
            material: PhysicsMaterial::default(),
            density: 1.0,
            contact_skin: 0.0,
        }
    }
}

impl<V: PhysicsVector> Component for ColliderProps<V> {
    const CLONE: ComponentClone<Self> = ComponentClone::copy();

    fn name() -> &'static str {
        V::COLLIDER_PROPS_NAME
    }
}
