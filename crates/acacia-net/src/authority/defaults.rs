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
mod tests {
    use super::*;
    #[cfg(feature = "dimension-2d")]
    use acacia_ecs::LocalTransform2D;
    #[cfg(feature = "dimension-3d")]
    use acacia_ecs::LocalTransform3D;
    use acacia_ecs::World;
    #[cfg(feature = "dimension-3d")]
    use glam::Quat;
    #[cfg(feature = "dimension-2d")]
    use glam::Vec2;
    use glam::Vec3;

    fn ctx(world: &World) -> ValidationCtx<'_> {
        ValidationCtx::defaults(world)
    }

    #[cfg(feature = "dimension-2d")]
    #[test]
    fn local_transform_2d_validator_accepts_within_speed() {
        let world = World::new();
        let prev = LocalTransform2D::identity();
        let curr = LocalTransform2D {
            position: Vec2::new(1.0, 0.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        };
        assert!(curr.validate(&prev, 1.0, &ctx(&world)).is_ok());
    }

    #[cfg(feature = "dimension-2d")]
    #[test]
    fn local_transform_2d_validator_rejects_speed_hack() {
        let world = World::new();
        let mut c = ValidationCtx::defaults(&world);
        c.max_speed = 50.0;
        let prev = LocalTransform2D::identity();
        let curr = LocalTransform2D {
            position: Vec2::new(100.0, 0.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        };
        let result = curr.validate(&prev, 0.001, &c);
        assert_eq!(result, Err(ViolationKind::SpeedHack));
    }

    #[cfg(feature = "dimension-3d")]
    #[test]
    fn local_transform_validator_accepts_within_speed() {
        let world = World::new();
        let prev = LocalTransform3D::identity();
        let curr = LocalTransform3D {
            position: Vec3::new(1.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        };
        // 1m at dt=1.0 means 1 m/s, well under the default 50 m/s cap.
        assert!(curr.validate(&prev, 1.0, &ctx(&world)).is_ok());
    }

    #[cfg(feature = "dimension-3d")]
    #[test]
    fn local_transform_validator_rejects_speed_hack() {
        // Speed-hack scenario from the task spec:
        //   move 100m in 1ms at max_speed = 50 m/s -> SpeedHack.
        let world = World::new();
        let mut c = ValidationCtx::defaults(&world);
        c.max_speed = 50.0;
        let prev = LocalTransform3D::identity();
        let curr = LocalTransform3D {
            position: Vec3::new(100.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        };
        // dt = 1ms = 0.001s. 50 m/s * 0.001 = 0.05m max -- 100m is a hack.
        let dt = 0.001_f32;
        let result = curr.validate(&prev, dt, &c);
        assert_eq!(result, Err(ViolationKind::SpeedHack));
    }

    #[test]
    fn velocity_validator_clamps_magnitude() {
        let world = World::new();
        let mut c = ValidationCtx::defaults(&world);
        c.max_velocity = 10.0;
        let prev = Velocity::zero();
        let curr = Velocity::new(Vec3::new(100.0, 0.0, 0.0));
        let result = curr.validate(&prev, 1.0, &c);
        assert_eq!(result, Err(ViolationKind::OverSpeed));
        let clamped = curr.clamp(&prev, &c);
        assert!((clamped.magnitude() - 10.0).abs() < 1e-4);
    }

    #[test]
    fn velocity_validator_accepts_within_cap() {
        let world = World::new();
        let prev = Velocity::zero();
        let curr = Velocity::new(Vec3::new(3.0, 4.0, 0.0));
        assert!(curr.validate(&prev, 1.0, &ctx(&world)).is_ok());
    }

    #[test]
    fn health_validator_rejects_negative() {
        let world = World::new();
        let prev = Health::full(100.0);
        let curr = Health::new(-10.0, 100.0);
        let result = curr.validate(&prev, 1.0, &ctx(&world));
        assert_eq!(result, Err(ViolationKind::HealthRange));
    }

    #[test]
    fn health_validator_clamps_negative_to_zero() {
        let world = World::new();
        let prev = Health::full(100.0);
        let curr = Health::new(-10.0, 100.0);
        let clamped = curr.clamp(&prev, &ctx(&world));
        assert_eq!(clamped.current, 0.0);
        assert_eq!(clamped.max, 100.0);
    }

    #[test]
    fn health_validator_clamps_above_max() {
        let world = World::new();
        let prev = Health::full(100.0);
        let curr = Health::new(250.0, 100.0);
        assert_eq!(
            curr.validate(&prev, 1.0, &ctx(&world)),
            Err(ViolationKind::HealthRange)
        );
        let clamped = curr.clamp(&prev, &ctx(&world));
        assert_eq!(clamped.current, 100.0);
    }

    #[test]
    fn register_default_validators_populates_registry() {
        let mut reg = ValidatorRegistry::new();
        register_default_validators(&mut reg);
        #[cfg(all(feature = "dimension-2d", feature = "dimension-3d"))]
        assert_eq!(reg.len(), 4);
        #[cfg(all(feature = "dimension-2d", not(feature = "dimension-3d")))]
        assert_eq!(reg.len(), 3);
        #[cfg(all(not(feature = "dimension-2d"), feature = "dimension-3d"))]
        assert_eq!(reg.len(), 3);
        #[cfg(not(any(feature = "dimension-2d", feature = "dimension-3d")))]
        assert_eq!(reg.len(), 2);
    }
}
