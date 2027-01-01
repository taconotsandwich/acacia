use acacia_core::Entity;
use acacia_core::engine::ToScript;
use glam::Vec3;
use rapier3d::prelude::*;

use crate::backend::RapierBackend3D;
use acacia_physics_rapier::dim3::isometry_from_rapier;

fn make_transform(pos: Vec3) -> acacia_ecs::Transform3D {
    acacia_ecs::Transform3D::identity().with_local_position(pos.to_script())
}

#[test]
fn writeback_reads_position_from_rapier() {
    let mut world = RapierBackend3D::new();
    let entity = Entity::new(1, 1);
    let body = RigidBodyBuilder::dynamic()
        .translation(Vector::new(1.0, 2.0, 3.0))
        .build();
    world.insert_body(entity, body);

    let rapier_body = world.body(entity).unwrap();
    let (pos, _rot) = isometry_from_rapier(rapier_body.position());
    assert!((pos.x - 1.0).abs() < 1e-5);
    assert!((pos.y - 2.0).abs() < 1e-5);
    assert!((pos.z - 3.0).abs() < 1e-5);
}

#[test]
fn writeback_updates_dynamic_body_position() {
    let mut world = RapierBackend3D::new();
    let entity = Entity::new(1, 1);

    let body = RigidBodyBuilder::dynamic()
        .translation(Vector::new(0.0, 10.0, 0.0))
        .build();
    let body_handle = world.insert_body(entity, body);
    let collider = ColliderBuilder::ball(0.5).build();
    world.insert_collider(entity, collider, body_handle);

    let config = acacia_physics3d::PhysicsSettings3D::default();
    let gravity = acacia_physics_rapier::dim3::vec3_to_rapier(config.gravity);
    world.core.integration_parameters.dt = config.fixed_timestep;

    for _ in 0..20 {
        world.step_simulation(&gravity);
    }

    let rapier_body = world.body(entity).unwrap();
    let (pos, _) = isometry_from_rapier(rapier_body.position());
    assert!(pos.y < 10.0, "Body should have fallen, y was {}", pos.y);

    let mut transform = make_transform(Vec3::new(0.0, 10.0, 0.0));
    let (new_pos, new_rot) = isometry_from_rapier(rapier_body.position());
    transform.set_local_position(new_pos.to_script());
    transform.set_local_rotation(new_rot.to_script());

    assert!(transform.local_position().y < 10.0);
}

#[test]
fn writeback_kinematic_body_not_gravity_affected() {
    let mut world = RapierBackend3D::new();
    let entity = Entity::new(1, 1);

    let body = RigidBodyBuilder::kinematic_position_based()
        .translation(Vector::new(0.0, 5.0, 0.0))
        .build();
    world.insert_body(entity, body);

    let config = acacia_physics3d::PhysicsSettings3D::default();
    let gravity = acacia_physics_rapier::dim3::vec3_to_rapier(config.gravity);
    world.core.integration_parameters.dt = config.fixed_timestep;

    for _ in 0..30 {
        world.step_simulation(&gravity);
    }

    let rapier_body = world.body(entity).unwrap();
    let (pos, _) = isometry_from_rapier(rapier_body.position());
    assert!(
        (pos.y - 5.0).abs() < 1e-5,
        "Kinematic body should not fall, y was {}",
        pos.y
    );
}
