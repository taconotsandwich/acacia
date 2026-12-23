//! The `CharacterController2D` and `CharacterController3D` call of a Rust
//! script: queue a move of its node for the next update. It runs what the C
//! ABI export behind its C# twin runs, and reaches the motion buffer of its
//! dimension only through the script context.
//!
//! A declared script declares `resource_write` for that buffer,
//! [`CharacterMotionBuffer2D`](super::CharacterMotionBuffer2D) or
//! [`CharacterMotionBuffer3D`](super::CharacterMotionBuffer3D).

use acacia_core::Entity;
use acacia_script_host::ctx::ScriptCtx;

use super::{CharacterController, CharacterControllerError};
use crate::math::PhysicsVector;

impl<V: PhysicsVector> CharacterController<V> {
    /// Queue `motion` for the character on `entity`. The next update resolves
    /// it with slide, step and ground detection; the motions queued for one
    /// character before then add up.
    pub fn move_by(ctx: &mut ScriptCtx<'_>, entity: Entity, motion: V) -> Result<(), CharacterControllerError> {
        if !motion.is_finite() {
            return Err(CharacterControllerError::NotFinite("motion"));
        }
        if !ctx.is_alive(entity) {
            return Err(CharacterControllerError::DeadNode);
        }
        let mut motions = ctx
            .resource_mut::<V::MotionBuffer>()
            .ok_or(CharacterControllerError::MissingMotionBuffer)?;
        motions.move_by(entity, motion);
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/character/script_world.rs"]
mod tests;
