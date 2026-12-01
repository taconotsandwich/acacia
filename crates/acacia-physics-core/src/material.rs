//! Per-collider friction, restitution, and combine-rule configuration.

use acacia_core::CombineMode;
use serde::{Deserialize, Serialize};

/// Surface material properties attached to a collider.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PhysicsMaterial {
    pub friction: f32,
    pub restitution: f32,
    pub friction_combine: CombineMode,
    pub restitution_combine: CombineMode,
}

impl Default for PhysicsMaterial {
    fn default() -> Self {
        Self {
            friction: 0.5,
            restitution: 0.0,
            friction_combine: CombineMode::Average,
            restitution_combine: CombineMode::Average,
        }
    }
}

impl PhysicsMaterial {
    /// Resolve the effective value between two materials for a given property.
    pub fn resolve(a_value: f32, a_mode: CombineMode, b_value: f32, b_mode: CombineMode) -> f32 {
        CombineMode::resolve(a_value, a_mode, b_value, b_mode)
    }

    /// Resolve effective friction between two materials.
    pub fn resolve_friction(a: &Self, b: &Self) -> f32 {
        Self::resolve(a.friction, a.friction_combine, b.friction, b.friction_combine)
    }

    /// Resolve effective restitution between two materials.
    pub fn resolve_restitution(a: &Self, b: &Self) -> f32 {
        Self::resolve(
            a.restitution,
            a.restitution_combine,
            b.restitution,
            b.restitution_combine,
        )
    }
}
