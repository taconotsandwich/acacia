use super::DomainCommand;

#[allow(unreachable_patterns)]
pub(super) fn apply(world: &mut acacia_ecs::World, cmd: DomainCommand) -> Option<DomainCommand> {
    match cmd {
        DomainCommand::SetRigidbody3D { entity, data } => {
            if world.is_alive(entity) {
                let Ok(rb) = crate::conversions::rigidbody_from_ffi(data) else {
                    return None;
                };
                if let Some(pw) = world.get_resource_mut::<acacia_physics::PhysicsWorld>() {
                    if pw.lookup_body(entity).is_some() {
                        pw.remove_body(entity);
                    }
                }
                world.add_component(entity, rb);
            }
            None
        }
        DomainCommand::SetVelocity { entity, velocity } => {
            if world.is_alive(entity) {
                if let Some(pw) = world.get_resource_mut::<acacia_physics::PhysicsWorld>() {
                    pw.set_velocity(
                        entity,
                        glam::Vec3::new(velocity[0], velocity[1], velocity[2]),
                    );
                }
            }
            None
        }
        DomainCommand::SetAngularVelocity { entity, velocity } => {
            if world.is_alive(entity) {
                if let Some(pw) = world.get_resource_mut::<acacia_physics::PhysicsWorld>() {
                    pw.set_angular_velocity(
                        entity,
                        glam::Vec3::new(velocity[0], velocity[1], velocity[2]),
                    );
                }
            }
            None
        }
        DomainCommand::MovePosition { entity, target } => {
            if world.is_alive(entity) {
                if let Some(pw) = world.get_resource_mut::<acacia_physics::PhysicsWorld>() {
                    pw.move_position(entity, glam::Vec3::new(target[0], target[1], target[2]));
                }
            }
            None
        }
        DomainCommand::MoveRotation { entity, target } => {
            if world.is_alive(entity) {
                if let Some(pw) = world.get_resource_mut::<acacia_physics::PhysicsWorld>() {
                    pw.move_rotation(
                        entity,
                        glam::Quat::from_xyzw(target[0], target[1], target[2], target[3]),
                    );
                }
            }
            None
        }
        DomainCommand::AddForce { entity, force } => {
            if world.is_alive(entity) {
                if let Some(buf) = world.get_resource_mut::<acacia_physics::ForceBuffer>() {
                    buf.add_force(entity, glam::Vec3::new(force[0], force[1], force[2]));
                }
            }
            None
        }
        DomainCommand::AddImpulse { entity, impulse } => {
            if world.is_alive(entity) {
                if let Some(buf) = world.get_resource_mut::<acacia_physics::ForceBuffer>() {
                    buf.add_impulse(entity, glam::Vec3::new(impulse[0], impulse[1], impulse[2]));
                }
            }
            None
        }
        DomainCommand::AddTorque { entity, torque } => {
            if world.is_alive(entity) {
                if let Some(buf) = world.get_resource_mut::<acacia_physics::ForceBuffer>() {
                    buf.add_torque(entity, glam::Vec3::new(torque[0], torque[1], torque[2]));
                }
            }
            None
        }
        DomainCommand::AddTorqueImpulse { entity, impulse } => {
            if world.is_alive(entity) {
                if let Some(buf) = world.get_resource_mut::<acacia_physics::ForceBuffer>() {
                    buf.add_torque_impulse(
                        entity,
                        glam::Vec3::new(impulse[0], impulse[1], impulse[2]),
                    );
                }
            }
            None
        }
        DomainCommand::AddForceAtPoint {
            entity,
            force,
            point,
        } => {
            if world.is_alive(entity) {
                if let Some(buf) = world.get_resource_mut::<acacia_physics::ForceBuffer>() {
                    buf.add_force_at_point(
                        entity,
                        glam::Vec3::new(force[0], force[1], force[2]),
                        glam::Vec3::new(point[0], point[1], point[2]),
                    );
                }
            }
            None
        }
        DomainCommand::AddImpulseAtPoint {
            entity,
            impulse,
            point,
        } => {
            if world.is_alive(entity) {
                if let Some(buf) = world.get_resource_mut::<acacia_physics::ForceBuffer>() {
                    buf.add_impulse_at_point(
                        entity,
                        glam::Vec3::new(impulse[0], impulse[1], impulse[2]),
                        glam::Vec3::new(point[0], point[1], point[2]),
                    );
                }
            }
            None
        }
        other => Some(other),
    }
}
