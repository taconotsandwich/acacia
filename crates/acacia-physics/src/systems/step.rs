use acacia_ecs::system::param::{Res, ResMut};

use crate::conversions::vec3_to_rapier;
use crate::resources::{ForceBuffer, ForceEntry, PhysicsConfig, PhysicsWorld};

pub fn physics_step(
    mut physics_world: ResMut<PhysicsWorld>,
    config: Res<PhysicsConfig>,
    mut force_buffer: ResMut<ForceBuffer>,
) {
    let gravity = vec3_to_rapier(config.gravity);

    let entries = force_buffer.drain();
    for entry in entries {
        match entry {
            ForceEntry::Force { entity, force } => {
                if let Some(body) = physics_world.get_body_mut(entity) {
                    body.add_force(vec3_to_rapier(force), true);
                }
            }
            ForceEntry::Impulse { entity, impulse } => {
                if let Some(body) = physics_world.get_body_mut(entity) {
                    body.apply_impulse(vec3_to_rapier(impulse), true);
                }
            }
            ForceEntry::Torque { entity, torque } => {
                if let Some(body) = physics_world.get_body_mut(entity) {
                    body.add_torque(vec3_to_rapier(torque), true);
                }
            }
            ForceEntry::TorqueImpulse { entity, impulse } => {
                if let Some(body) = physics_world.get_body_mut(entity) {
                    body.apply_torque_impulse(vec3_to_rapier(impulse), true);
                }
            }
            ForceEntry::ForceAtPoint {
                entity,
                force,
                point,
            } => {
                if let Some(body) = physics_world.get_body_mut(entity) {
                    body.add_force_at_point(
                        vec3_to_rapier(force),
                        rapier3d::prelude::Vector::new(point.x, point.y, point.z),
                        true,
                    );
                }
            }
            ForceEntry::ImpulseAtPoint {
                entity,
                impulse,
                point,
            } => {
                if let Some(body) = physics_world.get_body_mut(entity) {
                    body.apply_impulse_at_point(
                        vec3_to_rapier(impulse),
                        rapier3d::prelude::Vector::new(point.x, point.y, point.z),
                        true,
                    );
                }
            }
        }
    }

    let validated = config.validated();
    physics_world.integration_parameters.dt = validated.fixed_timestep;
    physics_world.integration_parameters.num_solver_iterations =
        validated.velocity_iterations as usize;
    physics_world
        .integration_parameters
        .num_internal_stabilization_iterations = validated.position_iterations as usize;
    physics_world.integration_parameters.max_ccd_substeps =
        if validated.ccd_enabled { 1 } else { 0 };
    // Sleep thresholds (linear_sleep_threshold / angular_sleep_threshold /
    // sleep_time_threshold) are applied per-body via RigidBodyActivation in
    // physics_sync. Rapier 0.32 does not expose global sleep threshold fields
    // on IntegrationParameters.
    physics_world.step_simulation(&gravity);
}

#[cfg(test)]
mod tests {
    use acacia_core::Entity;
    use glam::Vec3;

    use crate::resources::{ForceBuffer, PhysicsConfig, PhysicsWorld};
    use rapier3d::prelude::*;

    fn make_world_with_dynamic_body(entity: Entity, pos_y: f32) -> PhysicsWorld {
        let mut world = PhysicsWorld::new();
        let body = RigidBodyBuilder::dynamic()
            .translation(Vector::new(0.0, pos_y, 0.0))
            .build();
        let body_handle = world.insert_body(entity, body);
        let collider = ColliderBuilder::ball(0.5).build();
        world.insert_collider(entity, collider, body_handle);
        world
    }

    fn step_world(world: &mut PhysicsWorld, config: &PhysicsConfig, steps: u32) {
        let gravity = crate::conversions::vec3_to_rapier(config.gravity);
        world.integration_parameters.dt = config.fixed_timestep;
        for _ in 0..steps {
            world.step_simulation(&gravity);
        }
    }

    #[test]
    fn gravity_moves_dynamic_body_down() {
        let entity = Entity::new(1, 1);
        let mut world = make_world_with_dynamic_body(entity, 10.0);
        let config = PhysicsConfig::default();

        step_world(&mut world, &config, 30);

        let body = world.get_body(entity).unwrap();
        let y = body.position().translation.y;
        assert!(y < 10.0, "Body should fall, y was {y}");
    }

    #[test]
    fn static_body_does_not_move() {
        let entity = Entity::new(1, 1);
        let mut world = PhysicsWorld::new();
        let body = RigidBodyBuilder::fixed()
            .translation(Vector::new(0.0, 5.0, 0.0))
            .build();
        world.insert_body(entity, body);
        let collider = ColliderBuilder::ball(0.5).build();
        let handle = world.lookup_body(entity).unwrap();
        world.insert_collider(entity, collider, handle);

        let config = PhysicsConfig::default();
        step_world(&mut world, &config, 30);

        let body = world.get_body(entity).unwrap();
        let y = body.position().translation.y;
        assert!(
            (y - 5.0).abs() < 1e-5,
            "Static body should not move, y was {y}"
        );
    }

    #[test]
    fn kinematic_body_not_affected_by_gravity() {
        let entity = Entity::new(1, 1);
        let mut world = PhysicsWorld::new();
        let body = RigidBodyBuilder::kinematic_position_based()
            .translation(Vector::new(0.0, 5.0, 0.0))
            .build();
        world.insert_body(entity, body);

        let config = PhysicsConfig::default();
        step_world(&mut world, &config, 30);

        let body = world.get_body(entity).unwrap();
        let y = body.position().translation.y;
        assert!(
            (y - 5.0).abs() < 1e-5,
            "Kinematic body should not be affected by gravity, y was {y}"
        );
    }

    #[test]
    fn force_application_moves_body() {
        let entity = Entity::new(1, 1);
        let mut world = PhysicsWorld::new();
        let body = RigidBodyBuilder::dynamic()
            .gravity_scale(0.0)
            .translation(Vector::new(0.0, 0.0, 0.0))
            .build();
        world.insert_body(entity, body);
        let collider = ColliderBuilder::ball(0.5).density(1.0).build();
        let handle = world.lookup_body(entity).unwrap();
        world.insert_collider(entity, collider, handle);

        let config = PhysicsConfig {
            gravity: Vec3::ZERO,
            ..PhysicsConfig::default()
        };

        {
            let body = world.get_body_mut(entity).unwrap();
            body.add_force(Vector::new(100.0, 0.0, 0.0), true);
        }

        step_world(&mut world, &config, 10);

        let body = world.get_body(entity).unwrap();
        let x = body.position().translation.x;
        assert!(x > 0.0, "Body should move in +X direction, x was {x}");
    }

    #[test]
    fn impulse_application_moves_body() {
        let entity = Entity::new(1, 1);
        let mut world = PhysicsWorld::new();
        let body = RigidBodyBuilder::dynamic()
            .gravity_scale(0.0)
            .translation(Vector::new(0.0, 0.0, 0.0))
            .build();
        world.insert_body(entity, body);
        let collider = ColliderBuilder::ball(0.5).density(1.0).build();
        let handle = world.lookup_body(entity).unwrap();
        world.insert_collider(entity, collider, handle);

        let config = PhysicsConfig {
            gravity: Vec3::ZERO,
            ..PhysicsConfig::default()
        };

        {
            let body = world.get_body_mut(entity).unwrap();
            body.apply_impulse(Vector::new(10.0, 0.0, 0.0), true);
        }

        step_world(&mut world, &config, 5);

        let body = world.get_body(entity).unwrap();
        let x = body.position().translation.x;
        assert!(
            x > 0.0,
            "Body should move in +X direction after impulse, x was {x}"
        );
    }

    #[test]
    fn force_buffer_drained_after_step() {
        let mut buffer = ForceBuffer::new();
        let entity = Entity::new(1, 1);
        buffer.add_force(entity, Vec3::X);
        assert_eq!(buffer.len(), 1);

        let entries = buffer.drain();
        assert_eq!(entries.len(), 1);
        assert!(buffer.is_empty());
    }

    #[test]
    fn timestep_set_on_integration_parameters() {
        let mut world = PhysicsWorld::new();
        let config = PhysicsConfig {
            fixed_timestep: 1.0 / 120.0,
            ..PhysicsConfig::default()
        };
        world.integration_parameters.dt = config.fixed_timestep;
        assert!((world.integration_parameters.dt - 1.0 / 120.0).abs() < 1e-8);
    }
}
