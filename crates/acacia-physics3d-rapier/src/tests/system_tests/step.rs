use acacia_core::engine::EntityBits;
use acacia_core::{Entity, Vector3};
use rapier3d::prelude::*;

use crate::backend::RapierBackend3D;
use acacia_physics3d::PhysicsSettings3D;

fn make_world_with_dynamic_body(entity: Entity, pos_y: f32) -> RapierBackend3D {
    let mut world = RapierBackend3D::new();
    let body = RigidBodyBuilder::dynamic()
        .translation(Vector::new(0.0, pos_y, 0.0))
        .build();
    let body_handle = world.insert_body(entity, body);
    let collider = ColliderBuilder::ball(0.5).build();
    world.insert_collider(entity, collider, body_handle);
    world
}

fn step_world(world: &mut RapierBackend3D, config: &PhysicsSettings3D, steps: u32) {
    let gravity = acacia_physics_rapier::dim3::vec3_to_rapier(config.gravity);
    world.core.integration_parameters.dt = config.fixed_timestep;
    for _ in 0..steps {
        world.step_simulation(&gravity);
    }
}

#[test]
fn gravity_moves_dynamic_body_down() {
    let entity = Entity::new(1, 1);
    let mut world = make_world_with_dynamic_body(entity, 10.0);
    let config = PhysicsSettings3D::default();

    step_world(&mut world, &config, 30);

    let body = world.body(entity).unwrap();
    let y = body.position().translation.y;
    assert!(y < 10.0, "Body should fall, y was {y}");
}

#[test]
fn static_body_does_not_move() {
    let entity = Entity::new(1, 1);
    let mut world = RapierBackend3D::new();
    let body = RigidBodyBuilder::fixed()
        .translation(Vector::new(0.0, 5.0, 0.0))
        .build();
    world.insert_body(entity, body);
    let collider = ColliderBuilder::ball(0.5).build();
    let handle = world.lookup_body(entity).unwrap();
    world.insert_collider(entity, collider, handle);

    let config = PhysicsSettings3D::default();
    step_world(&mut world, &config, 30);

    let body = world.body(entity).unwrap();
    let y = body.position().translation.y;
    assert!((y - 5.0).abs() < 1e-5, "Static body should not move, y was {y}");
}

#[test]
fn kinematic_body_not_affected_by_gravity() {
    let entity = Entity::new(1, 1);
    let mut world = RapierBackend3D::new();
    let body = RigidBodyBuilder::kinematic_position_based()
        .translation(Vector::new(0.0, 5.0, 0.0))
        .build();
    world.insert_body(entity, body);

    let config = PhysicsSettings3D::default();
    step_world(&mut world, &config, 30);

    let body = world.body(entity).unwrap();
    let y = body.position().translation.y;
    assert!(
        (y - 5.0).abs() < 1e-5,
        "Kinematic body should not be affected by gravity, y was {y}"
    );
}

#[test]
fn force_application_moves_body() {
    let entity = Entity::new(1, 1);
    let mut world = RapierBackend3D::new();
    let body = RigidBodyBuilder::dynamic()
        .gravity_scale(0.0)
        .translation(Vector::new(0.0, 0.0, 0.0))
        .build();
    world.insert_body(entity, body);
    let collider = ColliderBuilder::ball(0.5).density(1.0).build();
    let handle = world.lookup_body(entity).unwrap();
    world.insert_collider(entity, collider, handle);

    let config = PhysicsSettings3D {
        gravity: Vector3::ZERO,
        ..PhysicsSettings3D::default()
    };

    {
        let body = world.body_mut(entity).unwrap();
        body.add_force(Vector::new(100.0, 0.0, 0.0), true);
    }

    step_world(&mut world, &config, 10);

    let body = world.body(entity).unwrap();
    let x = body.position().translation.x;
    assert!(x > 0.0, "Body should move in +X direction, x was {x}");
}

#[test]
fn impulse_application_moves_body() {
    let entity = Entity::new(1, 1);
    let mut world = RapierBackend3D::new();
    let body = RigidBodyBuilder::dynamic()
        .gravity_scale(0.0)
        .translation(Vector::new(0.0, 0.0, 0.0))
        .build();
    world.insert_body(entity, body);
    let collider = ColliderBuilder::ball(0.5).density(1.0).build();
    let handle = world.lookup_body(entity).unwrap();
    world.insert_collider(entity, collider, handle);

    let config = PhysicsSettings3D {
        gravity: Vector3::ZERO,
        ..PhysicsSettings3D::default()
    };

    {
        let body = world.body_mut(entity).unwrap();
        body.apply_impulse(Vector::new(10.0, 0.0, 0.0), true);
    }

    step_world(&mut world, &config, 5);

    let body = world.body(entity).unwrap();
    let x = body.position().translation.x;
    assert!(x > 0.0, "Body should move in +X direction after impulse, x was {x}");
}

#[test]
fn timestep_set_on_integration_parameters() {
    let mut world = RapierBackend3D::new();
    let config = PhysicsSettings3D {
        fixed_timestep: 1.0 / 120.0,
        ..PhysicsSettings3D::default()
    };
    world.core.integration_parameters.dt = config.fixed_timestep;
    assert!((world.core.integration_parameters.dt - 1.0 / 120.0).abs() < 1e-8);
}
