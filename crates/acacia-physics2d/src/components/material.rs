//! `PhysicsMaterial2D` — per-collider friction, restitution, and combine-rule
//! data. Mirrors the 3D analogue `acacia_physics3d::components::material` (see
//! `crates/acacia-physics/src/components/material.rs`) modulo the `2D` suffix.
//!
//! The 2D `CombineMode2D` enum is duplicated from the 3D `CombineMode` rather
//! than shared, matching the precedent set by `Layers2D` vs `Layers` (plan
//! deviation §2): the 2D physics crate intentionally does not depend on the
//! 3D one so the two surfaces can evolve independently. Both enums map to the
//! same rapier `CoefficientCombineRule` semantics — see `Self::priority` and
//! the resolve helpers below for the priority-driven combine rule.
//!
//! Combine-rule divergence from 3D: 2D wires `CombineMode2D` into rapier's
//! native `CoefficientCombineRule` (via `build_rapier_collider` in
//! `resources/world.rs`), which honors the data field per-contact. 3D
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

impl From<CombineMode2D> for rapier2d::dynamics::CoefficientCombineRule {
    fn from(mode: CombineMode2D) -> Self {
        match mode {
            CombineMode2D::Average => Self::Average,
            CombineMode2D::Minimum => Self::Min,
            CombineMode2D::Maximum => Self::Max,
            CombineMode2D::Multiply => Self::Multiply,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_defaults() {
        let mat = PhysicsMaterial2D::default();
        assert_eq!(mat.friction, 0.5);
        assert_eq!(mat.restitution, 0.0);
        assert_eq!(mat.friction_combine, CombineMode2D::Average);
        assert_eq!(mat.restitution_combine, CombineMode2D::Average);
    }

    #[test]
    fn combine_mode_priority_order() {
        assert!(CombineMode2D::Maximum.priority() > CombineMode2D::Multiply.priority());
        assert!(CombineMode2D::Multiply.priority() > CombineMode2D::Minimum.priority());
        assert!(CombineMode2D::Minimum.priority() > CombineMode2D::Average.priority());
    }

    #[test]
    fn resolve_average() {
        let result =
            PhysicsMaterial2D::resolve(0.4, CombineMode2D::Average, 0.6, CombineMode2D::Average);
        assert!((result - 0.5).abs() < f32::EPSILON);
    }

    #[test]
    fn resolve_maximum_wins_over_average() {
        let a = PhysicsMaterial2D {
            friction: 0.2,
            friction_combine: CombineMode2D::Maximum,
            ..Default::default()
        };
        let b = PhysicsMaterial2D {
            friction: 0.8,
            friction_combine: CombineMode2D::Average,
            ..Default::default()
        };
        let result = PhysicsMaterial2D::resolve_friction(&a, &b);
        assert!((result - 0.8).abs() < f32::EPSILON);
    }

    #[test]
    fn resolve_multiply() {
        let result =
            PhysicsMaterial2D::resolve(0.5, CombineMode2D::Multiply, 0.4, CombineMode2D::Multiply);
        assert!((result - 0.2).abs() < f32::EPSILON);
    }

    #[test]
    fn resolve_minimum() {
        let result =
            PhysicsMaterial2D::resolve(0.3, CombineMode2D::Minimum, 0.7, CombineMode2D::Minimum);
        assert!((result - 0.3).abs() < f32::EPSILON);
    }

    #[test]
    fn material_serde_round_trip() {
        let mat = PhysicsMaterial2D {
            friction: 0.3,
            restitution: 0.8,
            friction_combine: CombineMode2D::Maximum,
            restitution_combine: CombineMode2D::Multiply,
        };
        let json = serde_json::to_string(&mat).unwrap();
        let deserialized: PhysicsMaterial2D = serde_json::from_str(&json).unwrap();
        assert_eq!(mat, deserialized);
    }

    #[test]
    fn combine_mode_into_rapier() {
        use rapier2d::dynamics::CoefficientCombineRule;
        let avg: CoefficientCombineRule = CombineMode2D::Average.into();
        let min: CoefficientCombineRule = CombineMode2D::Minimum.into();
        let max: CoefficientCombineRule = CombineMode2D::Maximum.into();
        let mul: CoefficientCombineRule = CombineMode2D::Multiply.into();
        assert_eq!(avg, CoefficientCombineRule::Average);
        assert_eq!(min, CoefficientCombineRule::Min);
        assert_eq!(max, CoefficientCombineRule::Max);
        assert_eq!(mul, CoefficientCombineRule::Multiply);
    }
}
