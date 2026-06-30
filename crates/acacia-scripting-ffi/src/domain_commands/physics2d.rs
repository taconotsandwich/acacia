use glam::Vec2;

use super::Physics2dCommand;

pub(super) fn apply(world: &mut acacia_ecs::World, cmd: Physics2dCommand) {
    match cmd {
        Physics2dCommand::SetRigidbody2D { entity, data } => {
            if world.is_alive(entity) {
                let Ok(new_rb) = acacia_physics2d::ffi::rigidbody_from_ffi(
                    crate::ffi::rigidbody_2d::rigidbody_from_overlay(data),
                ) else {
                    return;
                };
                let prev_meta = world
                    .get_component::<acacia_physics2d::Rigidbody2D>(entity)
                    .map(|prev| (prev.world, prev.body_type));
                let needs_rebuild = prev_meta
                    .map(|(prev_world, prev_body_type)| {
                        prev_world != new_rb.world || prev_body_type != new_rb.body_type
                    })
                    .unwrap_or(false);
                if needs_rebuild {
                    let prev_world = prev_meta.map(|(w, _)| w).unwrap_or_default();
                    if let Some(worlds) =
                        world.get_resource_mut::<acacia_physics2d::resources::PhysicsWorlds2D>()
                    {
                        if let Some(pw) = worlds.get_mut(prev_world) {
                            if pw.lookup_body(entity).is_some() {
                                pw.remove_body(entity);
                            }
                        }
                    }
                }
                world.add_component(entity, new_rb);
            }
        }
        Physics2dCommand::SetLinearVelocity2D { entity, velocity } => {
            if world.is_alive(entity) {
                let world_id = entity_world_id_2d(world, entity);
                if let Some(worlds) =
                    world.get_resource_mut::<acacia_physics2d::resources::PhysicsWorlds2D>()
                {
                    if let Some(pw) = worlds.get_mut(world_id) {
                        if pw.lookup_body(entity).is_some() {
                            pw.set_linear_velocity(entity, Vec2::new(velocity[0], velocity[1]));
                        }
                    }
                }
            }
        }
        Physics2dCommand::SetAngularVelocity2D { entity, velocity } => {
            if world.is_alive(entity) {
                let world_id = entity_world_id_2d(world, entity);
                if let Some(worlds) =
                    world.get_resource_mut::<acacia_physics2d::resources::PhysicsWorlds2D>()
                {
                    if let Some(pw) = worlds.get_mut(world_id) {
                        if pw.lookup_body(entity).is_some() {
                            pw.set_angular_velocity(entity, velocity);
                        }
                    }
                }
            }
        }
        Physics2dCommand::ApplyForce2D {
            entity,
            force,
            mode,
        } => {
            if world.is_alive(entity) {
                if let Some(buf) =
                    world.get_resource_mut::<acacia_physics2d::resources::ForceBuffer2D>()
                {
                    buf.add(entity, Vec2::new(force[0], force[1]), mode);
                }
            }
        }
        Physics2dCommand::ApplyTorque2D { entity, torque } => {
            if world.is_alive(entity) {
                if let Some(buf) =
                    world.get_resource_mut::<acacia_physics2d::resources::ForceBuffer2D>()
                {
                    buf.add_torque(entity, torque);
                }
            }
        }
        Physics2dCommand::ApplyTorqueImpulse2D { entity, impulse } => {
            if world.is_alive(entity) {
                if let Some(buf) =
                    world.get_resource_mut::<acacia_physics2d::resources::ForceBuffer2D>()
                {
                    buf.add_torque_impulse(entity, impulse);
                }
            }
        }
        Physics2dCommand::ApplyForceAtPoint2D {
            entity,
            force,
            point,
        } => {
            if world.is_alive(entity) {
                if let Some(buf) =
                    world.get_resource_mut::<acacia_physics2d::resources::ForceBuffer2D>()
                {
                    buf.add_force_at_point(
                        entity,
                        Vec2::new(force[0], force[1]),
                        Vec2::new(point[0], point[1]),
                    );
                }
            }
        }
        Physics2dCommand::ApplyImpulseAtPoint2D {
            entity,
            impulse,
            point,
        } => {
            if world.is_alive(entity) {
                if let Some(buf) =
                    world.get_resource_mut::<acacia_physics2d::resources::ForceBuffer2D>()
                {
                    buf.add_impulse_at_point(
                        entity,
                        Vec2::new(impulse[0], impulse[1]),
                        Vec2::new(point[0], point[1]),
                    );
                }
            }
        }
        Physics2dCommand::WakeUp2D { entity } => {
            if world.is_alive(entity) {
                let world_id = entity_world_id_2d(world, entity);
                if let Some(worlds) =
                    world.get_resource_mut::<acacia_physics2d::resources::PhysicsWorlds2D>()
                {
                    if let Some(pw) = worlds.get_mut(world_id) {
                        if pw.lookup_body(entity).is_some() {
                            pw.wake_up(entity);
                        }
                    }
                }
            }
        }
    }
}

/// Resolve the `World2DId` the entity's 2D body lives in, reading the live
/// `Rigidbody2D` component. Mirrors `ffi::rigidbody_2d::entity_world_id`;
/// during a flush a preceding `SetRigidbody2D` is already live, so a later
/// velocity/wake command resolves against the updated world id.
fn entity_world_id_2d(
    world: &acacia_ecs::World,
    entity: acacia_core::Entity,
) -> acacia_physics2d::components::World2DId {
    world
        .get_component::<acacia_physics2d::Rigidbody2D>(entity)
        .map(|rb| rb.world)
        .unwrap_or_default()
}
