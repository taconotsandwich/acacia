//! `PhysicsMaterial2D` — per-collider friction, restitution, and combine-rule
//! data. Mirrors the 3D analogue `acacia_physics3d::components::material` (see
//! `crates/acacia-physics3d/src/components/material.rs`) modulo the `2D` suffix.
//!
//! The 2D `CombineMode2D` enum is duplicated from the 3D `CombineMode` rather
//! than shared, matching the precedent set by `Layers2D` vs `Layers` (plan
//! deviation §2): the 2D physics crate intentionally does not depend on the
//! 3D one so the two surfaces can evolve independently. Both enums map to the
//! same rapier `CoefficientCombineRule` semantics — see `Self::priority` and
//! the resolve helpers below for the priority-driven combine rule.
//!
//! Combine-rule divergence from 3D: 2D wires `CombineMode2D` into rapier's
//! native `CoefficientCombineRule` (via the backend crate's `combine_rule_2d`
//! free function, called from `build_rapier_collider`), which honors the data
//! field per-contact. The rapier mapping itself lives in the backend crate
//! (`acacia-physics2d-rapier`) so this API crate stays rapier-free. 3D
//! currently exposes equivalent fields and `resolve_*` helpers but does not
//! call them at collider-build time — 3D will converge to this pattern in a
//! follow-up branch (out of scope for `feature/physics-2d-material`).

use serde::{Deserialize, Serialize};

/// How two contacting `PhysicsMaterial2D` values are combined into the
/// effective coefficient for a contact pair. Identical semantics to the 3D
/// `CombineMode`. Priority: Maximum > Multiply > Minimum > Average — the
/// higher-priority rule wins when the two materials disagree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum CombineMode2D {
    #[default]
    Average,
    Minimum,
    Maximum,
    Multiply,
}

impl CombineMode2D {
    pub fn priority(self) -> u8 {
        match self {
            Self::Average => 1,
            Self::Minimum => 2,
            Self::Multiply => 3,
            Self::Maximum => 4,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PhysicsMaterial2D {
    pub friction: f32,
    pub restitution: f32,
    pub friction_combine: CombineMode2D,
    pub restitution_combine: CombineMode2D,
}

impl Default for PhysicsMaterial2D {
    fn default() -> Self {
        Self {
            friction: 0.5,
            restitution: 0.0,
            friction_combine: CombineMode2D::Average,
            restitution_combine: CombineMode2D::Average,
        }
    }
}

impl PhysicsMaterial2D {
    /// Resolve the effective value between two materials for a given property.
    pub fn resolve(
        a_value: f32,
        a_mode: CombineMode2D,
        b_value: f32,
        b_mode: CombineMode2D,
    ) -> f32 {
        let mode = if a_mode.priority() >= b_mode.priority() {
            a_mode
        } else {
            b_mode
        };
        match mode {
            CombineMode2D::Average => (a_value + b_value) / 2.0,
            CombineMode2D::Minimum => a_value.min(b_value),
            CombineMode2D::Maximum => a_value.max(b_value),
            CombineMode2D::Multiply => a_value * b_value,
        }
    }

    /// Resolve effective friction between two materials.
    pub fn resolve_friction(a: &Self, b: &Self) -> f32 {
        Self::resolve(
            a.friction,
            a.friction_combine,
            b.friction,
            b.friction_combine,
        )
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

#[cfg(test)]
#[path = "../tests/components/material/mod.rs"]
mod tests;
