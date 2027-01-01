//! The `Rigidbody2D` calls of a Rust script that reach the body of its node
//! in the physics world its rigidbody names: velocities, forces and waking.
//! Each runs the engine code the C ABI export behind its C# twin runs, and
//! reaches the world only through the script context. A write lands at
//! once; a body the physics world has not built yet keeps its velocities for
//! the step that builds it.
//!
//! A declared script declares `call_read(Rigidbody2D)` to call the functions
//! that take `&ScriptCtx`, and `call_write(Rigidbody2D)` to call
//! [`of`](Rigidbody2D::of), the setters and forces too: [`CallAccess`] says
//! what they reach. Every call reads the [`Rigidbody2D`] of the node and `of`
//! writes it, a body call reads or writes [`PhysicsWorlds2D`], and a force
//! call writes [`ForceBuffer2D`].

use acacia_core::{Entity, Vector2};
use acacia_physics_core::RigidbodyError;
use acacia_script_host::access::{CallAccess, layout_claim};
use acacia_script_host::ctx::ScriptCtx;
use acacia_script_host::registry::records::{
    CLAIM_AXIS_COMPONENT_READ, CLAIM_AXIS_COMPONENT_WRITE, CLAIM_AXIS_RESOURCE_READ, CLAIM_AXIS_RESOURCE_WRITE,
    LayoutClaim,
};

use super::{Rigidbody2D, WorldId2D};
use crate::resources::{ForceBuffer2D, PhysicsWorld2D, PhysicsWorlds2D};

impl CallAccess for Rigidbody2D {
    const READ: &'static [LayoutClaim] = &[
        layout_claim::<Rigidbody2D>("Rigidbody2D", CLAIM_AXIS_COMPONENT_READ),
        layout_claim::<PhysicsWorlds2D>("PhysicsWorlds2D", CLAIM_AXIS_RESOURCE_READ),
    ];
    const WRITE: &'static [LayoutClaim] = &[
        layout_claim::<Rigidbody2D>("Rigidbody2D", CLAIM_AXIS_COMPONENT_WRITE),
        layout_claim::<PhysicsWorlds2D>("PhysicsWorlds2D", CLAIM_AXIS_RESOURCE_WRITE),
        layout_claim::<ForceBuffer2D>("ForceBuffer2D", CLAIM_AXIS_RESOURCE_WRITE),
    ];
}

impl Rigidbody2D {
    /// The rigidbody on `entity`, or `None` when the node is dead or has
    /// none.
    pub fn of<'a>(ctx: &'a mut ScriptCtx<'_>, entity: Entity) -> Option<&'a mut Self> {
        ctx.get_on_mut::<Self>(entity)
    }

    /// The linear velocity of the body of `entity`. Before the body is built
    /// this is the velocity set for it, or zero when none was set.
    pub fn linear_velocity(ctx: &ScriptCtx<'_>, entity: Entity) -> Result<Vector2, RigidbodyError> {
        read_body(ctx, entity, |physics| physics.linear_velocity(entity))
            .map(|velocity| velocity.unwrap_or(Vector2::ZERO))
    }

    /// Set the linear velocity of the body of `entity`. A body that is not
    /// built starts with it.
    pub fn set_linear_velocity(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        velocity: Vector2,
    ) -> Result<(), RigidbodyError> {
        let velocity = finite(velocity, "velocity")?;
        write_body(ctx, entity, |worlds, id| {
            worlds.get_or_default(id).set_linear_velocity(entity, velocity);
        })
    }

    /// The angular velocity of the body of `entity`. Before the body is
    /// built this is the velocity set for it, or zero when none was set.
    pub fn angular_velocity(ctx: &ScriptCtx<'_>, entity: Entity) -> Result<f32, RigidbodyError> {
        read_body(ctx, entity, |physics| physics.angular_velocity(entity)).map(|velocity| velocity.unwrap_or(0.0))
    }

    /// Set the angular velocity of the body of `entity`. A body that is not
    /// built starts with it.
    pub fn set_angular_velocity(ctx: &mut ScriptCtx<'_>, entity: Entity, velocity: f32) -> Result<(), RigidbodyError> {
        let velocity = finite_scalar(velocity, "angular velocity")?;
        write_body(ctx, entity, |worlds, id| {
            worlds.get_or_default(id).set_angular_velocity(entity, velocity);
        })
    }

    /// Push the body of `entity` with `force` through the next physics step.
    pub fn add_force(ctx: &mut ScriptCtx<'_>, entity: Entity, force: Vector2) -> Result<(), RigidbodyError> {
        let force = finite(force, "force")?;
        queue(ctx, entity, |forces| forces.add_force(entity, force))
    }

    /// Change the momentum of the body of `entity` by `impulse` at the next
    /// physics step.
    pub fn add_impulse(ctx: &mut ScriptCtx<'_>, entity: Entity, impulse: Vector2) -> Result<(), RigidbodyError> {
        let impulse = finite(impulse, "impulse")?;
        queue(ctx, entity, |forces| forces.add_impulse(entity, impulse))
    }

    /// Turn the body of `entity` with `torque` through the next physics step.
    pub fn add_torque(ctx: &mut ScriptCtx<'_>, entity: Entity, torque: f32) -> Result<(), RigidbodyError> {
        let torque = finite_scalar(torque, "torque")?;
        queue(ctx, entity, |forces| forces.add_torque(entity, torque))
    }

    /// Change the angular momentum of the body of `entity` by `impulse` at
    /// the next physics step.
    pub fn add_torque_impulse(ctx: &mut ScriptCtx<'_>, entity: Entity, impulse: f32) -> Result<(), RigidbodyError> {
        let impulse = finite_scalar(impulse, "torque impulse")?;
        queue(ctx, entity, |forces| forces.add_torque_impulse(entity, impulse))
    }

    /// Push the body of `entity` with `force` at the world-space `position`
    /// through the next physics step.
    pub fn add_force_at_position(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        force: Vector2,
        position: Vector2,
    ) -> Result<(), RigidbodyError> {
        let force = finite(force, "force")?;
        let position = finite(position, "position")?;
        queue(ctx, entity, |forces| forces.add_force_at_point(entity, force, position))
    }

    /// Change the momentum of the body of `entity` by `impulse` at the
    /// world-space `position` at the next physics step.
    pub fn add_impulse_at_position(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        impulse: Vector2,
        position: Vector2,
    ) -> Result<(), RigidbodyError> {
        let impulse = finite(impulse, "impulse")?;
        let position = finite(position, "position")?;
        queue(ctx, entity, |forces| {
            forces.add_impulse_at_point(entity, impulse, position)
        })
    }

    /// Wake the body of `entity` from sleep. A body that is not built starts
    /// awake.
    pub fn wake_up(ctx: &mut ScriptCtx<'_>, entity: Entity) -> Result<(), RigidbodyError> {
        write_body(ctx, entity, |worlds, id| {
            if let Some(physics) = worlds.get_mut(id) {
                physics.wake_up(entity);
            }
        })
    }
}

/// The physics world the rigidbody of `entity` names.
fn world_id(ctx: &ScriptCtx<'_>, entity: Entity) -> Result<WorldId2D, RigidbodyError> {
    ctx.get_on::<Rigidbody2D>(entity)
        .map(|rigidbody| WorldId2D(rigidbody.world_id()))
        .ok_or(RigidbodyError::MissingRigidbody)
}

fn read_body<T>(
    ctx: &ScriptCtx<'_>,
    entity: Entity,
    read: impl FnOnce(&PhysicsWorld2D) -> Option<T>,
) -> Result<Option<T>, RigidbodyError> {
    let id = world_id(ctx, entity)?;
    let worlds = ctx
        .resource::<PhysicsWorlds2D>()
        .ok_or(RigidbodyError::MissingPhysicsWorld)?;
    Ok(worlds.get(id).and_then(read))
}

fn write_body(
    ctx: &mut ScriptCtx<'_>,
    entity: Entity,
    write: impl FnOnce(&mut PhysicsWorlds2D, WorldId2D),
) -> Result<(), RigidbodyError> {
    let id = world_id(ctx, entity)?;
    let mut worlds = ctx
        .resource_mut::<PhysicsWorlds2D>()
        .ok_or(RigidbodyError::MissingPhysicsWorld)?;
    write(&mut worlds, id);
    Ok(())
}

/// Add to the buffer the next physics step drains once its bodies are built.
fn queue(ctx: &mut ScriptCtx<'_>, entity: Entity, push: impl FnOnce(&mut ForceBuffer2D)) -> Result<(), RigidbodyError> {
    world_id(ctx, entity)?;
    let mut forces = ctx
        .resource_mut::<ForceBuffer2D>()
        .ok_or(RigidbodyError::MissingPhysicsWorld)?;
    push(&mut forces);
    Ok(())
}

fn finite(value: Vector2, name: &'static str) -> Result<Vector2, RigidbodyError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(RigidbodyError::NotFinite(name))
    }
}

fn finite_scalar(value: f32, name: &'static str) -> Result<f32, RigidbodyError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(RigidbodyError::NotFinite(name))
    }
}

#[cfg(test)]
#[path = "../../tests/components/rigidbody/script_world/mod.rs"]
mod tests;
