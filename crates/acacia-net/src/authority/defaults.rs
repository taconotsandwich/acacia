//! Default validators that ship with the authority module.
//!
//! Two dimension-neutral defaults are registered by
//! [`register_default_validators`]. Transform validators are also registered
//! for each selected dimension:
//! 1. `LocalTransformValidator2D` / `LocalTransformValidator3D` — distance moved / dt against
//!    `ctx.max_speed`; violation maps to `ViolationKind::SpeedHack` and
//!    is **rejected** (baseline restored). The spec example uses
//!    `self.translation` but the Rust component is named `position`
//!    (the design notes annotates this on the spec example).
//! 2. [`VelocityValidator`] — magnitude check against `ctx.max_velocity`;
//!    violation maps to `ViolationKind::OverSpeed` and is **clamped**.
//! 3. [`HealthValidator`] — out-of-range check on `current` against
//!    `[0.0, max]`; violation maps to `ViolationKind::HealthRange` and
//!    is **clamped** into range.
//!
//! Game code can register additional validators on the
//! [`ValidatorRegistry`](crate::authority::ValidatorRegistry) directly.
//! Default validators are not gateway-only: the same validator runs on
//! every owned entity that has the component.

#[cfg(feature = "dimension-2d")]
use acacia_ecs::LocalTransform2D;
#[cfg(feature = "dimension-3d")]
use acacia_ecs::LocalTransform3D;

use crate::authority::components::{Health, Velocity};
use crate::authority::validator::{
    NetworkValidator, ValidationCtx, ValidatorRegistry, ViolationKind,
};

// ---------------------------------------------------------------------------
// Local transforms: speed-hack detection.
// ---------------------------------------------------------------------------

/// Marker struct documenting the default `LocalTransform2D` validator.
#[cfg(feature = "dimension-2d")]
pub struct LocalTransformValidator2D;

#[cfg(feature = "dimension-2d")]
impl NetworkValidator for LocalTransform2D {
    fn validate(&self, prev: &Self, dt: f32, ctx: &ValidationCtx<'_>) -> Result<(), ViolationKind> {
        let dist = (self.position - prev.position).length();
        if dt <= 0.0 {
            if dist > 0.0 {
                return Err(ViolationKind::SpeedHack);
            }
            return Ok(());
        }
        if dist > ctx.max_speed * dt {
            return Err(ViolationKind::SpeedHack);
        }
        Ok(())
    }
}

/// Marker struct documenting that the engine ships a default validator
/// for `LocalTransform3D`. The validator is registered on the
/// `LocalTransform3D` type itself via the `NetworkValidator` impl below;
/// this struct exists only so users can name the default in docs and so
/// the re-export surface is symmetric with the other defaults.
#[cfg(feature = "dimension-3d")]
pub struct LocalTransformValidator3D;

#[cfg(feature = "dimension-3d")]
impl NetworkValidator for LocalTransform3D {
    fn validate(&self, prev: &Self, dt: f32, ctx: &ValidationCtx<'_>) -> Result<(), ViolationKind> {
        let dist = (self.position - prev.position).length();
        // dt can be zero on the very first validation tick (or in
        // synthetic tests). A zero dt with any nonzero displacement is
        // physically impossible -- treat it as a speed hack.
        if dt <= 0.0 {
            if dist > 0.0 {
                return Err(ViolationKind::SpeedHack);
            }
            return Ok(());
        }
        if dist > ctx.max_speed * dt {
            return Err(ViolationKind::SpeedHack);
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Velocity: magnitude clamp.
// ---------------------------------------------------------------------------

/// Marker for the default velocity validator.
pub struct VelocityValidator;

impl NetworkValidator for Velocity {
    fn validate(
        &self,
        _prev: &Self,
        _dt: f32,
        ctx: &ValidationCtx<'_>,
    ) -> Result<(), ViolationKind> {
        let mag = self.linear.length();
        if mag > ctx.max_velocity {
            return Err(ViolationKind::OverSpeed);
        }
        Ok(())
    }

    fn clamp(&self, _prev: &Self, ctx: &ValidationCtx<'_>) -> Self {
        let mag = self.linear.length();
        if mag <= ctx.max_velocity || mag == 0.0 {
            return *self;
        }
        let scaled = self.linear * (ctx.max_velocity / mag);
        Velocity { linear: scaled }
    }
}

// ---------------------------------------------------------------------------
// Health: range clamp.
// ---------------------------------------------------------------------------

/// Marker for the default health validator.
pub struct HealthValidator;

impl NetworkValidator for Health {
    fn validate(
        &self,
        _prev: &Self,
        _dt: f32,
        ctx: &ValidationCtx<'_>,
    ) -> Result<(), ViolationKind> {
        let upper = self.max.max(0.0).min(ctx.max_health);
        if self.current < 0.0 || self.current > upper {
            return Err(ViolationKind::HealthRange);
        }
        Ok(())
    }

    fn clamp(&self, _prev: &Self, ctx: &ValidationCtx<'_>) -> Self {
        let upper = self.max.max(0.0).min(ctx.max_health);
        let clamped = self.current.max(0.0).min(upper);
        Health {
            current: clamped,
            max: self.max,
        }
    }
}

// ---------------------------------------------------------------------------
// Registration helper.
// ---------------------------------------------------------------------------

/// Register the dimension-neutral defaults and transform validators for the
/// selected dimensions.
///
/// Call this from your `App` setup (or rely on [`crate::authority::AuthorityPlugin`]
/// which calls it for you).
pub fn register_default_validators(registry: &mut ValidatorRegistry) {
    #[cfg(feature = "dimension-2d")]
    registry.register::<LocalTransform2D>();
    #[cfg(feature = "dimension-3d")]
    registry.register::<LocalTransform3D>();
    registry.register::<Velocity>();
    registry.register::<Health>();
}

#[cfg(test)]
#[path = "../tests/authority/defaults/mod.rs"]
mod tests;
