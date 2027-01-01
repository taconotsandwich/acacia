//! The `Rigidbody3D` calls of a Rust script that reach the body of a node in
//! the physics world: velocities, forces, kinematic moves, mass and sleep.
//! Each runs the engine code the C ABI export behind its C# twin runs, and
//! reaches the world only through the script context. A write lands at once;
//! a body the physics world has not built yet keeps its velocities, kinematic
//! targets and sleep for the step that builds it.
//!
//! A declared script declares `call_read(Rigidbody3D)` to call the functions
//! that take `&ScriptCtx`, and `call_write(Rigidbody3D)` to call the setters,
//! forces and moves too: [`CallAccess`] says what they reach. Every call reads
//! the [`Rigidbody3D`] of the node, a body call reads or writes
//! [`PhysicsWorld3D`], a force call writes [`ForceBuffer3D`], and
//! [`center_of_mass`](Rigidbody3D::center_of_mass) reads [`Transform3D`].

use acacia_core::{Entity, Quaternion, Vector3};
use acacia_ecs::transform3d::Transform3D;
use acacia_physics_core::RigidbodyError;
use acacia_script_host::access::{CallAccess, layout_claim};
use acacia_script_host::ctx::ScriptCtx;
use acacia_script_host::registry::records::{
    CLAIM_AXIS_COMPONENT_READ, CLAIM_AXIS_RESOURCE_READ, CLAIM_AXIS_RESOURCE_WRITE, LayoutClaim,
};

use super::Rigidbody3D;
use crate::engine;
use crate::resources::{ForceBuffer3D, PhysicsWorld3D};

impl CallAccess for Rigidbody3D {
    const READ: &'static [LayoutClaim] = &[
        layout_claim::<Rigidbody3D>("Rigidbody3D", CLAIM_AXIS_COMPONENT_READ),
        layout_claim::<Transform3D>("Transform3D", CLAIM_AXIS_COMPONENT_READ),
        layout_claim::<PhysicsWorld3D>("PhysicsWorld3D", CLAIM_AXIS_RESOURCE_READ),
    ];
    const WRITE: &'static [LayoutClaim] = &[
        layout_claim::<PhysicsWorld3D>("PhysicsWorld3D", CLAIM_AXIS_RESOURCE_WRITE),
        layout_claim::<ForceBuffer3D>("ForceBuffer3D", CLAIM_AXIS_RESOURCE_WRITE),
    ];
}

impl Rigidbody3D {
    /// The linear velocity of the body of `entity`. Before the body is built
    /// this is the velocity set for it, or zero when none was set.
    pub fn linear_velocity(ctx: &ScriptCtx<'_>, entity: Entity) -> Result<Vector3, RigidbodyError> {
        read_body(ctx, entity, |physics| {
            physics.linear_velocity(entity).unwrap_or(Vector3::ZERO)
        })
    }

    /// Set the linear velocity of the body of `entity`. A body that is not
    /// built starts with it.
    pub fn set_linear_velocity(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        velocity: Vector3,
    ) -> Result<(), RigidbodyError> {
        let velocity = finite(velocity, "velocity")?;
        write_body(ctx, entity, |physics| physics.set_linear_velocity(entity, velocity))
    }

    /// The angular velocity of the body of `entity`. Before the body is
    /// built this is the velocity set for it, or zero when none was set.
    pub fn angular_velocity(ctx: &ScriptCtx<'_>, entity: Entity) -> Result<Vector3, RigidbodyError> {
        read_body(ctx, entity, |physics| {
            physics.angular_velocity(entity).unwrap_or(Vector3::ZERO)
        })
    }

    /// Set the angular velocity of the body of `entity`. A body that is not
    /// built starts with it.
    pub fn set_angular_velocity(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        velocity: Vector3,
    ) -> Result<(), RigidbodyError> {
        let velocity = finite(velocity, "angular velocity")?;
        write_body(ctx, entity, |physics| physics.set_angular_velocity(entity, velocity))
    }

    /// Push the body of `entity` with `force` through the next physics step.
    pub fn add_force(ctx: &mut ScriptCtx<'_>, entity: Entity, force: Vector3) -> Result<(), RigidbodyError> {
        let force = finite(force, "force")?;
        queue(ctx, entity, |forces| forces.add_force(entity, force))
    }

    /// Change the momentum of the body of `entity` by `impulse` at the next
    /// physics step.
    pub fn add_impulse(ctx: &mut ScriptCtx<'_>, entity: Entity, impulse: Vector3) -> Result<(), RigidbodyError> {
        let impulse = finite(impulse, "impulse")?;
        queue(ctx, entity, |forces| forces.add_impulse(entity, impulse))
    }

    /// Turn the body of `entity` with `torque` through the next physics step.
    pub fn add_torque(ctx: &mut ScriptCtx<'_>, entity: Entity, torque: Vector3) -> Result<(), RigidbodyError> {
        let torque = finite(torque, "torque")?;
        queue(ctx, entity, |forces| forces.add_torque(entity, torque))
    }

    /// Change the angular momentum of the body of `entity` by `impulse` at
    /// the next physics step.
    pub fn add_torque_impulse(ctx: &mut ScriptCtx<'_>, entity: Entity, impulse: Vector3) -> Result<(), RigidbodyError> {
        let impulse = finite(impulse, "torque impulse")?;
        queue(ctx, entity, |forces| forces.add_torque_impulse(entity, impulse))
    }

    /// Push the body of `entity` with `force` at the world-space `position`
    /// through the next physics step.
    pub fn add_force_at_position(
        ctx: &mut ScriptCtx<'_>,
        entity: Entity,
        force: Vector3,
        position: Vector3,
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
        impulse: Vector3,
        position: Vector3,
    ) -> Result<(), RigidbodyError> {
        let impulse = finite(impulse, "impulse")?;
        let position = finite(position, "position")?;
        queue(ctx, entity, |forces| {
            forces.add_impulse_at_point(entity, impulse, position)
        })
    }

    /// Move the kinematic body of `entity` to `target` on the next physics
    /// step. A body that is not built moves there on its first step.
    pub fn move_position(ctx: &mut ScriptCtx<'_>, entity: Entity, target: Vector3) -> Result<(), RigidbodyError> {
        let target = finite(target, "target position")?;
        write_body(ctx, entity, |physics| physics.move_position(entity, target))
    }

    /// Turn the kinematic body of `entity` to `target` on the next physics
    /// step. A body that is not built turns there on its first step.
    pub fn move_rotation(ctx: &mut ScriptCtx<'_>, entity: Entity, target: Quaternion) -> Result<(), RigidbodyError> {
        let target = rotation(target, "target rotation")?;
        write_body(ctx, entity, |physics| physics.move_rotation(entity, target))
    }

    /// The mass of the body of `entity`: before the body is built, its mass
    /// override, or 1.
    pub fn mass(ctx: &ScriptCtx<'_>, entity: Entity) -> Result<f32, RigidbodyError> {
        let rigidbody = ctx
            .get_on::<Self>(entity)
            .map(|rigidbody| *rigidbody)
            .ok_or(RigidbodyError::MissingRigidbody)?;
        let physics = ctx
            .resource::<PhysicsWorld3D>()
            .ok_or(RigidbodyError::MissingPhysicsWorld)?;
        Ok(physics.mass(entity).unwrap_or_else(|| engine::unbuilt_mass(&rigidbody)))
    }

    /// The world-space center of mass of the body of `entity`: before the
    /// body is built, the local position of the node.
    pub fn center_of_mass(ctx: &ScriptCtx<'_>, entity: Entity) -> Result<Vector3, RigidbodyError> {
        let center = read_body(ctx, entity, |physics| physics.center_of_mass(entity))?;
        Ok(center.unwrap_or_else(|| engine::unbuilt_center_of_mass(ctx.get_on::<Transform3D>(entity).as_deref())))
    }

    /// Whether the body of `entity` sleeps. A body that is not built is
    /// awake unless it was put to sleep.
    pub fn is_sleeping(ctx: &ScriptCtx<'_>, entity: Entity) -> Result<bool, RigidbodyError> {
        read_body(ctx, entity, |physics| physics.is_sleeping(entity).unwrap_or(false))
    }

    /// Wake the body of `entity` from sleep. A body that is not built starts
    /// awake.
    pub fn wake_up(ctx: &mut ScriptCtx<'_>, entity: Entity) -> Result<(), RigidbodyError> {
        write_body(ctx, entity, |physics| physics.wake_up(entity))
    }

    /// Put the body of `entity` to sleep, which stops it. A body that is not
    /// built starts asleep.
    pub fn sleep(ctx: &mut ScriptCtx<'_>, entity: Entity) -> Result<(), RigidbodyError> {
        write_body(ctx, entity, |physics| physics.sleep(entity))
    }
}

fn require_rigidbody(ctx: &ScriptCtx<'_>, entity: Entity) -> Result<(), RigidbodyError> {
    match ctx.get_on::<Rigidbody3D>(entity) {
        Some(_) => Ok(()),
        None => Err(RigidbodyError::MissingRigidbody),
    }
}

fn read_body<T>(
    ctx: &ScriptCtx<'_>,
    entity: Entity,
    read: impl FnOnce(&PhysicsWorld3D) -> T,
) -> Result<T, RigidbodyError> {
    require_rigidbody(ctx, entity)?;
    let physics = ctx
        .resource::<PhysicsWorld3D>()
        .ok_or(RigidbodyError::MissingPhysicsWorld)?;
    Ok(read(&physics))
}

fn write_body(
    ctx: &mut ScriptCtx<'_>,
    entity: Entity,
    write: impl FnOnce(&mut PhysicsWorld3D),
) -> Result<(), RigidbodyError> {
    require_rigidbody(ctx, entity)?;
    let mut physics = ctx
        .resource_mut::<PhysicsWorld3D>()
        .ok_or(RigidbodyError::MissingPhysicsWorld)?;
    write(&mut physics);
    Ok(())
}

/// Add to the buffer the next physics step drains once its bodies are built.
fn queue(ctx: &mut ScriptCtx<'_>, entity: Entity, push: impl FnOnce(&mut ForceBuffer3D)) -> Result<(), RigidbodyError> {
    require_rigidbody(ctx, entity)?;
    let mut forces = ctx
        .resource_mut::<ForceBuffer3D>()
        .ok_or(RigidbodyError::MissingPhysicsWorld)?;
    push(&mut forces);
    Ok(())
}

fn finite(value: Vector3, name: &'static str) -> Result<Vector3, RigidbodyError> {
    if value.is_finite() {
        Ok(value)
    } else {
        Err(RigidbodyError::NotFinite(name))
    }
}

/// `value` as a rotation the C ABI also accepts: finite and not the zero
/// quaternion.
fn rotation(value: Quaternion, name: &'static str) -> Result<Quaternion, RigidbodyError> {
    if !value.is_finite() {
        return Err(RigidbodyError::NotFinite(name));
    }
    let length_squared = value.length_squared();
    if length_squared.is_finite() && length_squared > 0.0 {
        Ok(value)
    } else {
        Err(RigidbodyError::ZeroRotation(name))
    }
}

#[cfg(test)]
#[path = "../../tests/components/rigidbody/script_world/mod.rs"]
mod tests;
