//! The per-callback script context.
//!
//! [`ScriptCtx`] is the single argument threaded through every lifecycle
//! callback. In this commit it exposes only the *identity* and *time* surface:
//! the owning [`Entity`] and the frame/fixed timing. Components, resources,
//! hierarchy and structural commands arrive in commit 5.
//!
//! The time types are chosen to match the engine's authoritative
//! [`acacia_scripting_core::time::TimeResource`] exactly: `delta_time` and
//! `fixed_delta_time` are `f32` seconds, `elapsed` is `f64` seconds.

use acacia_ecs::Entity;

/// Context passed by reference into every lifecycle callback.
///
/// Fields are private; read them through the accessors. Construct one with
/// [`ScriptCtx::new`] (used by tests today and by the dispatcher in later
/// commits).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ScriptCtx {
    entity: Entity,
    delta_time: f32,
    fixed_delta_time: f32,
    elapsed: f64,
}

impl ScriptCtx {
    /// Build a context for `entity` with the given timing.
    ///
    /// `delta_time` and `fixed_delta_time` are seconds (`f32`); `elapsed` is
    /// seconds since startup (`f64`) - the same shapes the engine's
    /// `TimeResource` carries.
    pub fn new(entity: Entity, delta_time: f32, fixed_delta_time: f32, elapsed: f64) -> Self {
        Self {
            entity,
            delta_time,
            fixed_delta_time,
            elapsed,
        }
    }

    /// The entity this script instance is attached to.
    pub fn entity(&self) -> Entity {
        self.entity
    }

    /// Seconds elapsed since the previous frame (variable timestep).
    pub fn delta_time(&self) -> f32 {
        self.delta_time
    }

    /// The fixed timestep in seconds, used by `fixed_update`.
    pub fn fixed_delta_time(&self) -> f32 {
        self.fixed_delta_time
    }

    /// Seconds elapsed since startup.
    pub fn elapsed(&self) -> f64 {
        self.elapsed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accessors_round_trip_construction() {
        let entity = Entity::new(7, 2);
        let cx = ScriptCtx::new(entity, 0.016, 0.02, 42.5);
        assert_eq!(cx.entity(), entity);
        assert_eq!(cx.delta_time(), 0.016);
        assert_eq!(cx.fixed_delta_time(), 0.02);
        assert_eq!(cx.elapsed(), 42.5);
    }

    #[test]
    fn ctx_is_copy_and_comparable() {
        let cx = ScriptCtx::new(Entity::new(1, 1), 0.5, 0.02, 1.0);
        let copy = cx;
        assert_eq!(cx, copy);
    }
}
