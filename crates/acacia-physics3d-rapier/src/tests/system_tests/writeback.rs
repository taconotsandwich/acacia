use acacia_core::Entity;
use glam::{Quat, Vec3};
use rapier3d::prelude::*;

use crate::backend::RapierBackend3D;
use crate::conversions::isometry_from_rapier;

fn make_transform(pos: Vec3) -> acacia_ecs::LocalTransform3D {
    acacia_ecs::LocalTransform3D {
        position: pos,
        rotation: Quat::IDENTITY,
        scale: Vec3::ONE,
    }
}

#[test]
fn writeback_reads_position_from_rapier() {
    let mut world = RapierBackend3D::new();
    let entity = Entity::new(1, 1);
    let body = RigidBodyBuilder::dynamic()
        .translation(Vector::new(1.0, 2.0, 3.0))
        .build();
    world.insert_body(entity, body);

    let rapier_body = world.get_body(entity).unwrap();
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

    let config = acacia_physics3d::PhysicsConfig3D::default();
    let gravity = crate::conversions::vec3_to_rapier(config.gravity);
    world.integration_parameters.dt = config.fixed_timestep;

    for _ in 0..20 {
        world.step_simulation(&gravity);
    }

    let rapier_body = world.get_body(entity).unwrap();
    let (pos, _) = isometry_from_rapier(rapier_body.position());
    assert!(pos.y < 10.0, "Body should have fallen, y was {}", pos.y);

    let mut transform = make_transform(Vec3::new(0.0, 10.0, 0.0));
    let (new_pos, new_rot) = isometry_from_rapier(rapier_body.position());
    transform.position = new_pos;
    transform.rotation = new_rot;

    assert!(transform.position.y < 10.0);
}

#[test]
fn writeback_kinematic_body_not_gravity_affected() {
    let mut world = RapierBackend3D::new();
    let entity = Entity::new(1, 1);

    let body = RigidBodyBuilder::kinematic_position_based()
        .translation(Vector::new(0.0, 5.0, 0.0))
        .build();
    world.insert_body(entity, body);

    let config = acacia_physics3d::PhysicsConfig3D::default();
    let gravity = crate::conversions::vec3_to_rapier(config.gravity);
    world.integration_parameters.dt = config.fixed_timestep;

    for _ in 0..30 {
        world.step_simulation(&gravity);
    }

    let rapier_body = world.get_body(entity).unwrap();
    let (pos, _) = isometry_from_rapier(rapier_body.position());
    assert!(
        (pos.y - 5.0).abs() < 1e-5,
        "Kinematic body should not fall, y was {}",
        pos.y
    );
}

#[test]
fn exclusive_writeback_skips_a_disabled_body() {
    use acacia_ecs::{GlobalTransform3D, LocalTransform3D, World};
    use acacia_physics3d::systems::writeback::physics_writeback_exclusive;
    use acacia_physics3d::{PhysicsConfig3D, PhysicsWorld3D, Rigidbody3D};

    let mut world = World::new();
    world.register_component::<Rigidbody3D>("Rigidbody3D");
    world.register_component::<GlobalTransform3D>("GlobalTransform3D");
    world.register_component::<LocalTransform3D>("LocalTransform3D");

    let mut physics = PhysicsWorld3D::from_backend(Box::new(RapierBackend3D::new()));
    let rb = Rigidbody3D::default();
    let pose = GlobalTransform3D {
        position: Vec3::new(1.0, 2.0, 3.0),
        ..GlobalTransform3D::identity()
    };
    let mut spawn = |world: &mut World| {
        let entity = world.spawn();
        world.add_component(entity, rb);
        world.add_component(entity, GlobalTransform3D::identity());
        world.add_component(entity, LocalTransform3D::identity());
        physics.sync_entity(entity, &rb, &pose, None, None, &PhysicsConfig3D::default());
        entity
    };
    let enabled = spawn(&mut world);
    let disabled = spawn(&mut world);
    world.set_component_enabled::<Rigidbody3D>(disabled, false);
    world.insert_resource(physics);

    physics_writeback_exclusive(&mut world);

    let position = |entity| {
        world
            .get_component::<LocalTransform3D>(entity)
            .unwrap()
            .position
    };
    assert_eq!(position(enabled), pose.position);
    assert_eq!(position(disabled), Vec3::ZERO);
}
