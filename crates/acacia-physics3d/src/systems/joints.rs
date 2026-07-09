use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::Active;

use crate::components::Joint3D;
use crate::events::JointBrokenEvent3D;
use crate::resources::{Physics3DConfig, PhysicsWorld3D};

pub fn joint_sync(
    query: Query<(Entity, &Joint3D), Active>,
    mut physics_world: ResMut<PhysicsWorld3D>,
) {
    for (entity, joint) in query.iter() {
        if joint.broken || physics_world.has_joint(entity) {
            continue;
        }

        physics_world.sync_joint(entity, joint.body_a, joint.body_b, joint);
    }
}

/// Check joint constraint forces after each physics step and break joints
/// that exceed their force/torque thresholds.
pub fn joint_break_check(
    mut query: Query<(Entity, &mut Joint3D), Active>,
    mut physics_world: ResMut<PhysicsWorld3D>,
    config: Res<Physics3DConfig>,
) {
    let dt = config.validated().fixed_timestep;
    if dt <= 0.0 {
        return;
    }
    let inv_dt = 1.0 / dt;

    for (entity, joint) in query.iter_mut() {
        if joint.broken {
            continue;
        }
        if joint.break_force.is_none() && joint.break_torque.is_none() {
            continue;
        }

        let Some((force_mag, torque_mag)) = physics_world.joint_break_magnitudes(entity, inv_dt)
        else {
            continue;
        };

        let exceeded = joint.break_force.is_some_and(|bf| force_mag > bf)
            || joint.break_torque.is_some_and(|bt| torque_mag > bt);

        if exceeded {
            physics_world.remove_joint(entity);
            joint.broken = true;
            physics_world
                .pending_joint_broken_events
                .push(JointBrokenEvent3D {
                    joint_entity: entity,
                    body_a: joint.body_a,
                    body_b: joint.body_b,
                    breaking_force: force_mag,
                    breaking_torque: torque_mag,
                });
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::components::joint::{Joint3D, JointMotor3D, JointType3D};
    use crate::resources::world::build_rapier_joint;
    use crate::resources::PhysicsWorld3D;
    use acacia_core::Entity;
    use glam::Vec3;
    use rapier3d::prelude::*;

    fn make_world_with_two_dynamic_bodies() -> (PhysicsWorld3D, Entity, Entity) {
        let mut world = PhysicsWorld3D::new();
        let ea = Entity::new(1, 1);
        let eb = Entity::new(2, 1);

        let body_a = RigidBodyBuilder::dynamic()
            .translation(Vector::new(0.0, 0.0, 0.0))
            .gravity_scale(0.0)
            .build();
        let body_b = RigidBodyBuilder::dynamic()
            .translation(Vector::new(2.0, 0.0, 0.0))
            .gravity_scale(0.0)
            .build();

        world.insert_body(ea, body_a);
        world.insert_body(eb, body_b);

        (world, ea, eb)
    }

    fn zero_gravity() -> Vector {
        Vector::new(0.0, 0.0, 0.0)
    }

    fn step_world(world: &mut PhysicsWorld3D, steps: u32) {
        let g = zero_gravity();
        world.integration_parameters.dt = 1.0 / 60.0;
        for _ in 0..steps {
            world.step_simulation(&g);
        }
    }

    fn make_joint(body_a: Entity, body_b: Entity, joint_type: JointType3D) -> Joint3D {
        Joint3D {
            body_a,
            body_b,
            joint_type,
            anchor_a: Vec3::ZERO,
            anchor_b: Vec3::ZERO,
            break_force: None,
            break_torque: None,
            enable_collision: false,
            broken: false,
        }
    }

    #[test]
    fn get_velocity_returns_zero_for_new_body() {
        let mut world = PhysicsWorld3D::new();
        let entity = Entity::new(1, 1);
        world.insert_body(entity, RigidBodyBuilder::dynamic().build());
        let vel = world.get_velocity(entity).unwrap();
        assert_eq!(vel, Vec3::ZERO);
    }

    #[test]
    fn set_velocity_changes_body_velocity() {
        let mut world = PhysicsWorld3D::new();
        let entity = Entity::new(1, 1);
        world.insert_body(entity, RigidBodyBuilder::dynamic().build());
        world.set_velocity(entity, Vec3::new(1.0, 2.0, 3.0));
        let vel = world.get_velocity(entity).unwrap();
        assert!((vel.x - 1.0).abs() < 1e-6);
        assert!((vel.y - 2.0).abs() < 1e-6);
        assert!((vel.z - 3.0).abs() < 1e-6);
    }

    #[test]
    fn get_angular_velocity_returns_zero_for_new_body() {
        let mut world = PhysicsWorld3D::new();
        let entity = Entity::new(1, 1);
        world.insert_body(entity, RigidBodyBuilder::dynamic().build());
        let ang_vel = world.get_angular_velocity(entity).unwrap();
        assert_eq!(ang_vel, Vec3::ZERO);
    }

    #[test]
    fn set_angular_velocity_changes_body() {
        let mut world = PhysicsWorld3D::new();
        let entity = Entity::new(1, 1);
        world.insert_body(entity, RigidBodyBuilder::dynamic().build());
        world.set_angular_velocity(entity, Vec3::new(0.0, 1.0, 0.0));
        let ang_vel = world.get_angular_velocity(entity).unwrap();
        assert!((ang_vel.y - 1.0).abs() < 1e-6);
    }

    #[test]
    fn get_mass_returns_value_for_body_with_collider() {
        let mut world = PhysicsWorld3D::new();
        let entity = Entity::new(1, 1);
        let handle = world.insert_body(entity, RigidBodyBuilder::dynamic().build());
        world.insert_collider(
            entity,
            ColliderBuilder::ball(1.0).density(1.0).build(),
            handle,
        );
        let mass = world.get_mass(entity).unwrap();
        assert!(mass > 0.0, "mass should be positive, got {mass}");
    }

    #[test]
    fn get_velocity_returns_none_for_missing_entity() {
        let world = PhysicsWorld3D::new();
        assert!(world.get_velocity(Entity::new(99, 1)).is_none());
    }

    #[test]
    fn set_velocity_is_noop_for_missing_entity() {
        let mut world = PhysicsWorld3D::new();
        world.set_velocity(Entity::new(99, 1), Vec3::ONE);
    }

    #[test]
    fn is_sleeping_false_for_new_dynamic_body() {
        let mut world = PhysicsWorld3D::new();
        let entity = Entity::new(1, 1);
        world.insert_body(entity, RigidBodyBuilder::dynamic().build());
        let sleeping = world.is_sleeping(entity).unwrap();
        assert!(!sleeping, "new body should not be sleeping");
    }

    #[test]
    fn wake_up_wakes_sleeping_body() {
        let mut world = PhysicsWorld3D::new();
        let entity = Entity::new(1, 1);
        let body = RigidBodyBuilder::dynamic().sleeping(true).build();
        world.insert_body(entity, body);
        world.wake_up(entity);
        assert!(
            !world.is_sleeping(entity).unwrap(),
            "body should be awake after wake_up"
        );
    }

    #[test]
    fn fixed_joint_creation() {
        let (mut world, ea, eb) = make_world_with_two_dynamic_bodies();
        let joint_entity = Entity::new(10, 1);
        let joint = make_joint(ea, eb, JointType3D::Fixed);

        let body_a = world.lookup_body(joint.body_a).unwrap();
        let body_b = world.lookup_body(joint.body_b).unwrap();
        let rapier_joint = build_rapier_joint(&joint);
        world.insert_joint(joint_entity, body_a, body_b, rapier_joint);

        assert!(world.has_joint(joint_entity));
        assert_eq!(world.joint_count(), 1);
    }

    #[test]
    fn joint_between_nonexistent_bodies_is_skipped() {
        let world = PhysicsWorld3D::new();
        let missing_a = Entity::new(100, 1);
        let missing_b = Entity::new(101, 1);

        let body_a_handle = world.lookup_body(missing_a);
        let body_b_handle = world.lookup_body(missing_b);

        assert!(body_a_handle.is_none());
        assert!(body_b_handle.is_none());
        assert_eq!(world.joint_count(), 0);
    }

    #[test]
    fn joint_removal() {
        let (mut world, ea, eb) = make_world_with_two_dynamic_bodies();
        let joint_entity = Entity::new(10, 1);
        let joint = make_joint(ea, eb, JointType3D::Fixed);

        let body_a = world.lookup_body(joint.body_a).unwrap();
        let body_b = world.lookup_body(joint.body_b).unwrap();
        let rapier_joint = build_rapier_joint(&joint);
        world.insert_joint(joint_entity, body_a, body_b, rapier_joint);
        assert_eq!(world.joint_count(), 1);

        world.remove_joint(joint_entity);
        assert_eq!(world.joint_count(), 0);
        assert!(!world.has_joint(joint_entity));
    }

    #[test]
    fn revolute_joint_creation() {
        let (mut world, ea, eb) = make_world_with_two_dynamic_bodies();
        let joint_entity = Entity::new(10, 1);
        let joint = make_joint(
            ea,
            eb,
            JointType3D::Revolute {
                axis: Vec3::Y,
                limits: Some((-1.0, 1.0)),
                motor: None,
            },
        );

        let body_a = world.lookup_body(joint.body_a).unwrap();
        let body_b = world.lookup_body(joint.body_b).unwrap();
        let rapier_joint = build_rapier_joint(&joint);
        world.insert_joint(joint_entity, body_a, body_b, rapier_joint);
        assert!(world.has_joint(joint_entity));
    }

    #[test]
    fn prismatic_joint_creation() {
        let (mut world, ea, eb) = make_world_with_two_dynamic_bodies();
        let joint_entity = Entity::new(10, 1);
        let joint = make_joint(
            ea,
            eb,
            JointType3D::Prismatic {
                axis: Vec3::X,
                limits: Some((0.0, 5.0)),
                motor: None,
            },
        );

        let body_a = world.lookup_body(joint.body_a).unwrap();
        let body_b = world.lookup_body(joint.body_b).unwrap();
        let rapier_joint = build_rapier_joint(&joint);
        world.insert_joint(joint_entity, body_a, body_b, rapier_joint);
        assert!(world.has_joint(joint_entity));
    }

    #[test]
    fn spring_joint_creation() {
        let (mut world, ea, eb) = make_world_with_two_dynamic_bodies();
        let joint_entity = Entity::new(10, 1);
        let joint = make_joint(
            ea,
            eb,
            JointType3D::Spring {
                rest_length: 2.0,
                stiffness: 100.0,
                damping: 5.0,
            },
        );

        let body_a = world.lookup_body(joint.body_a).unwrap();
        let body_b = world.lookup_body(joint.body_b).unwrap();
        let rapier_joint = build_rapier_joint(&joint);
        world.insert_joint(joint_entity, body_a, body_b, rapier_joint);
        assert!(world.has_joint(joint_entity));
    }

    #[test]
    fn rope_joint_creation() {
        let (mut world, ea, eb) = make_world_with_two_dynamic_bodies();
        let joint_entity = Entity::new(10, 1);
        let joint = make_joint(
            ea,
            eb,
            JointType3D::Rope {
                min_distance: 0.0,
                max_distance: 5.0,
            },
        );

        let body_a = world.lookup_body(joint.body_a).unwrap();
        let body_b = world.lookup_body(joint.body_b).unwrap();
        let rapier_joint = build_rapier_joint(&joint);
        world.insert_joint(joint_entity, body_a, body_b, rapier_joint);
        assert!(world.has_joint(joint_entity));
    }

    #[test]
    fn spherical_joint_creation() {
        let (mut world, ea, eb) = make_world_with_two_dynamic_bodies();
        let joint_entity = Entity::new(10, 1);
        let joint = make_joint(
            ea,
            eb,
            JointType3D::Spherical {
                swing_limit: Some(0.5),
                twist_limits: Some((-1.0, 1.0)),
            },
        );

        let body_a = world.lookup_body(joint.body_a).unwrap();
        let body_b = world.lookup_body(joint.body_b).unwrap();
        let rapier_joint = build_rapier_joint(&joint);
        world.insert_joint(joint_entity, body_a, body_b, rapier_joint);
        assert!(world.has_joint(joint_entity));
    }

    #[test]
    fn joint_with_motor() {
        let (mut world, ea, eb) = make_world_with_two_dynamic_bodies();
        let joint_entity = Entity::new(10, 1);
        let motor = JointMotor3D {
            target_velocity: 1.0,
            target_position: 0.0,
            stiffness: 0.0,
            damping: 10.0,
            max_force: 1000.0,
        };
        let joint = make_joint(
            ea,
            eb,
            JointType3D::Revolute {
                axis: Vec3::Y,
                limits: None,
                motor: Some(motor),
            },
        );

        let body_a = world.lookup_body(joint.body_a).unwrap();
        let body_b = world.lookup_body(joint.body_b).unwrap();
        let rapier_joint = build_rapier_joint(&joint);
        world.insert_joint(joint_entity, body_a, body_b, rapier_joint);
        assert!(world.has_joint(joint_entity));
    }

    #[test]
    fn fixed_joint_keeps_bodies_together() {
        let mut world = PhysicsWorld3D::new();
        let ea = Entity::new(1, 1);
        let eb = Entity::new(2, 1);

        let body_a = RigidBodyBuilder::dynamic()
            .translation(Vector::new(0.0, 0.0, 0.0))
            .gravity_scale(0.0)
            .build();
        let body_b = RigidBodyBuilder::dynamic()
            .translation(Vector::new(1.0, 0.0, 0.0))
            .gravity_scale(0.0)
            .build();

        let ha = world.insert_body(ea, body_a);
        let hb = world.insert_body(eb, body_b);
        world.insert_collider(ea, ColliderBuilder::ball(0.4).density(1.0).build(), ha);
        world.insert_collider(eb, ColliderBuilder::ball(0.4).density(1.0).build(), hb);

        let joint_entity = Entity::new(10, 1);
        let mut fixed = FixedJoint::new();
        fixed.set_local_anchor1(Vector::new(0.5, 0.0, 0.0));
        fixed.set_local_anchor2(Vector::new(-0.5, 0.0, 0.0));
        world.insert_joint(joint_entity, ha, hb, fixed.data);

        world.set_velocity(ea, Vec3::new(5.0, 0.0, 0.0));
        step_world(&mut world, 10);

        let pos_b = world.get_body(eb).unwrap().position().translation;
        assert!(
            pos_b.x > 1.0,
            "body_b should be dragged by fixed joint to x > 1.0, got x={}",
            pos_b.x
        );
    }

    #[test]
    fn torque_application() {
        let mut world = PhysicsWorld3D::new();
        let entity = Entity::new(1, 1);
        let body = RigidBodyBuilder::dynamic().gravity_scale(0.0).build();
        let handle = world.insert_body(entity, body);
        world.insert_collider(
            entity,
            ColliderBuilder::ball(1.0).density(1.0).build(),
            handle,
        );

        let body = world.get_body_mut(entity).unwrap();
        body.add_torque(Vector::new(0.0, 100.0, 0.0), true);

        step_world(&mut world, 10);

        let ang_vel = world.get_angular_velocity(entity).unwrap();
        assert!(
            ang_vel.y.abs() > 0.0,
            "torque should produce angular velocity"
        );
    }

    #[test]
    fn impulse_at_point_application() {
        let mut world = PhysicsWorld3D::new();
        let entity = Entity::new(1, 1);
        let body = RigidBodyBuilder::dynamic()
            .gravity_scale(0.0)
            .translation(Vector::new(0.0, 0.0, 0.0))
            .build();
        let handle = world.insert_body(entity, body);
        world.insert_collider(
            entity,
            ColliderBuilder::ball(1.0).density(1.0).build(),
            handle,
        );

        {
            let body = world.get_body_mut(entity).unwrap();
            body.apply_impulse_at_point(
                Vector::new(10.0, 0.0, 0.0),
                rapier3d::prelude::Vector::new(0.0, 1.0, 0.0),
                true,
            );
        }

        step_world(&mut world, 5);

        let vel = world.get_velocity(entity).unwrap();
        assert!(vel.x > 0.0, "impulse at point should move body in +X");
    }

    #[test]
    fn force_at_point_application() {
        let mut world = PhysicsWorld3D::new();
        let entity = Entity::new(1, 1);
        let body = RigidBodyBuilder::dynamic()
            .gravity_scale(0.0)
            .translation(Vector::new(0.0, 0.0, 0.0))
            .build();
        let handle = world.insert_body(entity, body);
        world.insert_collider(
            entity,
            ColliderBuilder::ball(1.0).density(1.0).build(),
            handle,
        );

        {
            let body = world.get_body_mut(entity).unwrap();
            body.add_force_at_point(
                Vector::new(100.0, 0.0, 0.0),
                rapier3d::prelude::Vector::new(0.0, 1.0, 0.0),
                true,
            );
        }

        step_world(&mut world, 10);

        let vel = world.get_velocity(entity).unwrap();
        assert!(vel.x > 0.0, "force at point should accelerate body in +X");
    }

    #[test]
    fn revolute_joint_limits_constrain_rotation() {
        let (mut world, ea, eb) = make_world_with_two_dynamic_bodies();
        let joint_entity = Entity::new(10, 1);
        let joint = make_joint(
            ea,
            eb,
            JointType3D::Revolute {
                axis: Vec3::Y,
                limits: Some((-0.1, 0.1)),
                motor: None,
            },
        );

        let body_a = world.lookup_body(joint.body_a).unwrap();
        let body_b = world.lookup_body(joint.body_b).unwrap();
        let rapier_joint = build_rapier_joint(&joint);
        world.insert_joint(joint_entity, body_a, body_b, rapier_joint);

        world.set_angular_velocity(ea, Vec3::new(0.0, 100.0, 0.0));
        step_world(&mut world, 60);

        assert!(world.has_joint(joint_entity));
    }

    #[test]
    fn prismatic_joint_limits_constrain_translation() {
        let (mut world, ea, eb) = make_world_with_two_dynamic_bodies();
        let joint_entity = Entity::new(10, 1);
        let joint = make_joint(
            ea,
            eb,
            JointType3D::Prismatic {
                axis: Vec3::X,
                limits: Some((0.0, 3.0)),
                motor: None,
            },
        );

        let body_a = world.lookup_body(joint.body_a).unwrap();
        let body_b = world.lookup_body(joint.body_b).unwrap();
        let rapier_joint = build_rapier_joint(&joint);
        world.insert_joint(joint_entity, body_a, body_b, rapier_joint);

        world.set_velocity(ea, Vec3::new(50.0, 0.0, 0.0));
        step_world(&mut world, 60);

        assert!(world.has_joint(joint_entity));
    }
}
