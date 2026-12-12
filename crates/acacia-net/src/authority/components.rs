//! Authority-level component types.
//!
//! The default validators for `LocalTransform2D`, `LocalTransform3D`,
//! `Velocity`, and `Health` ship in `defaults.rs`. Both local transforms
//! live in `acacia-ecs`; this module defines authority-level `Velocity`
//! and `Health` that match the semantics the validators assume (signed
//! floating-point with `current`/`max` so range clamping is meaningful).
//! The pre-existing `acacia_ecs::component::Health` is an unsigned tag for
//! the ECS test suite and is not the same type.

use acacia_ecs::{Component, ComponentClone};
use glam::Vec3;

/// World-space linear velocity in meters/second. Authority-level
/// component; the validator checks magnitude against `ValidationCtx::max_velocity`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Velocity {
    pub linear: Vec3,
}

impl Velocity {
    /// Construct a zero velocity.
    pub fn zero() -> Self {
        Self { linear: Vec3::ZERO }
    }

    /// Construct from a linear velocity vector.
    pub fn new(linear: Vec3) -> Self {
        Self { linear }
    }

    /// Magnitude of the linear velocity.
    pub fn magnitude(&self) -> f32 {
        self.linear.length()
    }
}

impl Default for Velocity {
    fn default() -> Self {
        Self::zero()
    }
}

impl Component for Velocity {
    const CLONE: ComponentClone<Self> = ComponentClone::copy();

    fn name() -> &'static str {
        "Velocity"
    }
}

/// Signed floating-point health with a max-capacity ceiling. The
/// validator clamps `current` into `[0.0, max]` -- for example,
/// `current = -10.0` clamps to `0`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Health {
    pub current: f32,
    pub max: f32,
}

impl Health {
    /// New full-health value with the given max.
    pub fn full(max: f32) -> Self {
        Self { current: max, max }
    }

    /// New `(current, max)` pair.
    pub fn new(current: f32, max: f32) -> Self {
        Self { current, max }
    }

    /// True when the entity is dead (`current <= 0.0`).
    pub fn is_dead(&self) -> bool {
        self.current <= 0.0
    }
}

impl Default for Health {
    fn default() -> Self {
        Self::full(100.0)
    }
}

impl Component for Health {
    const CLONE: ComponentClone<Self> = ComponentClone::copy();

    fn name() -> &'static str {
        "Health"
    }
}

#[cfg(test)]
#[path = "../tests/authority/components/mod.rs"]
mod tests;
