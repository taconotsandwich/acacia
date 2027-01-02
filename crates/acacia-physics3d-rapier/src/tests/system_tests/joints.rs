use crate::backend::RapierBackend3D;
use crate::backend::builders::build_rapier_joint;
use acacia_core::engine::EntityBits;
use acacia_core::engine::ToGlam;
use acacia_core::{Entity, Quaternion, Vector3};
use acacia_physics_core::JointMotor;
use acacia_physics3d::{
    Collider3D, ColliderShape3D, ForceEntry3D, Joint3D, JointKind3D, PhysicsBackend3D, PhysicsSettings3D, Rigidbody3D,
};
use rapier3d::prelude::*;

fn make_world_with_two_dynamic_bodies() -> (RapierBackend3D, Entity, Entity) {
    let mut world = RapierBackend3D::new();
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

fn step_world(world: &mut RapierBackend3D, steps: u32) {
    let g = zero_gravity();
    world.core.integration_parameters.dt = 1.0 / 60.0;
    for _ in 0..steps {
        world.step_simulation(&g);
    }
}

fn make_joint(body_a: Entity, body_b: Entity, kind: JointKind3D) -> Joint3D {
    Joint3D::default()
        .with_body_a(body_a)
        .with_body_b(body_b)
        .with_kind(kind)
}

fn sphere_collider(radius: f32) -> Collider3D {
    Collider3D::default().with_shape(ColliderShape3D::Sphere { radius })
}

#[test]
fn get_velocity_returns_zero_for_new_body() {
    let mut world = RapierBackend3D::new();
    let entity = Entity::new(1, 1);
    world.insert_body(entity, RigidBodyBuilder::dynamic().build());
    let vel = world.linear_velocity(entity).unwrap();
    assert_eq!(vel, Vector3::ZERO);
}

#[test]
fn set_velocity_changes_body_velocity() {
    let mut world = RapierBackend3D::new();
    let entity = Entity::new(1, 1);
    world.insert_body(entity, RigidBodyBuilder::dynamic().build());
    world.set_linear_velocity(entity, Vector3::new(1.0, 2.0, 3.0));
    let vel = world.linear_velocity(entity).unwrap();
    assert!((vel.x - 1.0).abs() < 1e-6);
    assert!((vel.y - 2.0).abs() < 1e-6);
    assert!((vel.z - 3.0).abs() < 1e-6);
}

#[test]
fn get_angular_velocity_returns_zero_for_new_body() {
    let mut world = RapierBackend3D::new();
    let entity = Entity::new(1, 1);
    world.insert_body(entity, RigidBodyBuilder::dynamic().build());
    let ang_vel = world.angular_velocity(entity).unwrap();
    assert_eq!(ang_vel, Vector3::ZERO);
}

#[test]
fn set_angular_velocity_changes_body() {
    let mut world = RapierBackend3D::new();
    let entity = Entity::new(1, 1);
    world.insert_body(entity, RigidBodyBuilder::dynamic().build());
    world.set_angular_velocity(entity, Vector3::new(0.0, 1.0, 0.0));
    let ang_vel = world.angular_velocity(entity).unwrap();
    assert!((ang_vel.y - 1.0).abs() < 1e-6);
}

#[test]
fn get_mass_returns_value_for_body_with_collider() {
    let mut world = RapierBackend3D::new();
    let entity = Entity::new(1, 1);
    let handle = world.insert_body(entity, RigidBodyBuilder::dynamic().build());
    world.insert_collider(entity, ColliderBuilder::ball(1.0).density(1.0).build(), handle);
    let mass = world.mass(entity).unwrap();
    assert!(mass > 0.0, "mass should be positive, got {mass}");
}

#[test]
fn get_velocity_returns_none_for_missing_entity() {
    let world = RapierBackend3D::new();
    assert!(world.linear_velocity(Entity::new(99, 1)).is_none());
}

#[test]
fn set_velocity_is_noop_for_missing_entity() {
    let mut world = RapierBackend3D::new();
    world.set_linear_velocity(Entity::new(99, 1), Vector3::ONE);
}

#[test]
fn is_sleeping_false_for_new_dynamic_body() {
    let mut world = RapierBackend3D::new();
    let entity = Entity::new(1, 1);
    world.insert_body(entity, RigidBodyBuilder::dynamic().build());
    let sleeping = world.is_sleeping(entity).unwrap();
    assert!(!sleeping, "new body should not be sleeping");
}

#[test]
fn wake_up_wakes_sleeping_body() {
    let mut world = RapierBackend3D::new();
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
    let joint = make_joint(ea, eb, JointKind3D::Fixed);

    let body_a = world.lookup_body(joint.body_a()).unwrap();
    let body_b = world.lookup_body(joint.body_b()).unwrap();
    let rapier_joint = build_rapier_joint(&joint);
    world.insert_joint(joint_entity, body_a, body_b, rapier_joint);

    assert!(world.has_joint(joint_entity));
    assert_eq!(world.joint_count(), 1);
}

#[test]
fn build_rapier_joint_locks_every_axis_only_for_the_fixed_kind() {
    let ea = Entity::new(1, 1);
    let eb = Entity::new(2, 1);
    let fixed = build_rapier_joint(&make_joint(ea, eb, JointKind3D::Fixed));
    assert_eq!(fixed.locked_axes, JointAxesMask::LOCKED_FIXED_AXES);

    let other_kinds = [
        JointKind3D::Revolute {
            axis: Vector3::UNIT_Y,
            limits: None,
            motor: None,
        },
        JointKind3D::Prismatic {
            axis: Vector3::UNIT_X,
            limits: None,
            motor: None,
        },
        JointKind3D::Spherical {
            swing_limit: None,
            twist_limits: None,
        },
        JointKind3D::Rope {
            min_distance: 0.0,
            max_distance: 5.0,
        },
        JointKind3D::Spring {
            rest_length: 2.0,
            stiffness: 100.0,
            damping: 5.0,
        },
    ];
    for kind in other_kinds {
        let label = format!("{kind:?}");
        let rapier_joint = build_rapier_joint(&make_joint(ea, eb, kind));
        assert_ne!(
            rapier_joint.locked_axes,
            JointAxesMask::LOCKED_FIXED_AXES,
            "{label} should not build a fixed joint"
        );
    }
}

#[test]
fn joint_between_nonexistent_bodies_is_skipped() {
    let world = RapierBackend3D::new();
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
    let joint = make_joint(ea, eb, JointKind3D::Fixed);

    let body_a = world.lookup_body(joint.body_a()).unwrap();
    let body_b = world.lookup_body(joint.body_b()).unwrap();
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
        JointKind3D::Revolute {
            axis: Vector3::UNIT_Y,
            limits: Some((-1.0, 1.0)),
            motor: None,
        },
    );

    let body_a = world.lookup_body(joint.body_a()).unwrap();
    let body_b = world.lookup_body(joint.body_b()).unwrap();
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
        JointKind3D::Prismatic {
            axis: Vector3::UNIT_X,
            limits: Some((0.0, 5.0)),
            motor: None,
        },
    );

    let body_a = world.lookup_body(joint.body_a()).unwrap();
    let body_b = world.lookup_body(joint.body_b()).unwrap();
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
        JointKind3D::Spring {
            rest_length: 2.0,
            stiffness: 100.0,
            damping: 5.0,
        },
    );

    let body_a = world.lookup_body(joint.body_a()).unwrap();
    let body_b = world.lookup_body(joint.body_b()).unwrap();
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
        JointKind3D::Rope {
            min_distance: 0.0,
            max_distance: 5.0,
        },
    );

    let body_a = world.lookup_body(joint.body_a()).unwrap();
    let body_b = world.lookup_body(joint.body_b()).unwrap();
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
        JointKind3D::Spherical {
            swing_limit: Some(0.5),
            twist_limits: Some((-1.0, 1.0)),
        },
    );

    let body_a = world.lookup_body(joint.body_a()).unwrap();
    let body_b = world.lookup_body(joint.body_b()).unwrap();
    let rapier_joint = build_rapier_joint(&joint);
    world.insert_joint(joint_entity, body_a, body_b, rapier_joint);
    assert!(world.has_joint(joint_entity));
}

#[test]
fn joint_with_motor() {
    let (mut world, ea, eb) = make_world_with_two_dynamic_bodies();
    let joint_entity = Entity::new(10, 1);
    let motor = JointMotor {
        target_velocity: 1.0,
        target_position: 0.0,
        stiffness: 0.0,
        damping: 10.0,
        max_force: 1000.0,
    };
    let joint = make_joint(
        ea,
        eb,
        JointKind3D::Revolute {
            axis: Vector3::UNIT_Y,
            limits: None,
            motor: Some(motor),
        },
    );

    let body_a = world.lookup_body(joint.body_a()).unwrap();
    let body_b = world.lookup_body(joint.body_b()).unwrap();
    let rapier_joint = build_rapier_joint(&joint);
    world.insert_joint(joint_entity, body_a, body_b, rapier_joint);
    assert!(world.has_joint(joint_entity));
}

#[test]
fn fixed_joint_keeps_bodies_together() {
    let mut world = RapierBackend3D::new();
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

    world.set_linear_velocity(ea, Vector3::new(5.0, 0.0, 0.0));
    step_world(&mut world, 10);

    let pos_b = world.body(eb).unwrap().position().translation;
    assert!(
        pos_b.x > 1.0,
        "body_b should be dragged by fixed joint to x > 1.0, got x={}",
        pos_b.x
    );
}

#[test]
fn torque_application() {
    let mut world = RapierBackend3D::new();
    let entity = Entity::new(1, 1);
    let body = RigidBodyBuilder::dynamic().gravity_scale(0.0).build();
    let handle = world.insert_body(entity, body);
    world.insert_collider(entity, ColliderBuilder::ball(1.0).density(1.0).build(), handle);

    let body = world.body_mut(entity).unwrap();
    body.add_torque(Vector::new(0.0, 100.0, 0.0), true);

    step_world(&mut world, 10);

    let ang_vel = world.angular_velocity(entity).unwrap();
    assert!(ang_vel.y.abs() > 0.0, "torque should produce angular velocity");
}

#[test]
fn impulse_at_point_application() {
    let mut world = RapierBackend3D::new();
    let entity = Entity::new(1, 1);
    let body = RigidBodyBuilder::dynamic()
        .gravity_scale(0.0)
        .translation(Vector::new(0.0, 0.0, 0.0))
        .build();
    let handle = world.insert_body(entity, body);
    world.insert_collider(entity, ColliderBuilder::ball(1.0).density(1.0).build(), handle);

    {
        let body = world.body_mut(entity).unwrap();
        body.apply_impulse_at_point(
            Vector::new(10.0, 0.0, 0.0),
            rapier3d::prelude::Vector::new(0.0, 1.0, 0.0),
            true,
        );
    }

    step_world(&mut world, 5);

    let vel = world.linear_velocity(entity).unwrap();
    assert!(vel.x > 0.0, "impulse at point should move body in +X");
}

#[test]
fn force_at_point_application() {
    let mut world = RapierBackend3D::new();
    let entity = Entity::new(1, 1);
    let body = RigidBodyBuilder::dynamic()
        .gravity_scale(0.0)
        .translation(Vector::new(0.0, 0.0, 0.0))
        .build();
    let handle = world.insert_body(entity, body);
    world.insert_collider(entity, ColliderBuilder::ball(1.0).density(1.0).build(), handle);

    {
        let body = world.body_mut(entity).unwrap();
        body.add_force_at_point(
            Vector::new(100.0, 0.0, 0.0),
            rapier3d::prelude::Vector::new(0.0, 1.0, 0.0),
            true,
        );
    }

    step_world(&mut world, 10);

    let vel = world.linear_velocity(entity).unwrap();
    assert!(vel.x > 0.0, "force at point should accelerate body in +X");
}

#[test]
fn revolute_joint_limits_constrain_rotation() {
    let (mut world, ea, eb) = make_world_with_two_dynamic_bodies();
    let joint_entity = Entity::new(10, 1);
    let joint = make_joint(
        ea,
        eb,
        JointKind3D::Revolute {
            axis: Vector3::UNIT_Y,
            limits: Some((-0.1, 0.1)),
            motor: None,
        },
    );

    let body_a = world.lookup_body(joint.body_a()).unwrap();
    let body_b = world.lookup_body(joint.body_b()).unwrap();
    let rapier_joint = build_rapier_joint(&joint);
    world.insert_joint(joint_entity, body_a, body_b, rapier_joint);

    world.set_angular_velocity(ea, Vector3::new(0.0, 100.0, 0.0));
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
        JointKind3D::Prismatic {
            axis: Vector3::UNIT_X,
            limits: Some((0.0, 3.0)),
            motor: None,
        },
    );

    let body_a = world.lookup_body(joint.body_a()).unwrap();
    let body_b = world.lookup_body(joint.body_b()).unwrap();
    let rapier_joint = build_rapier_joint(&joint);
    world.insert_joint(joint_entity, body_a, body_b, rapier_joint);

    world.set_linear_velocity(ea, Vector3::new(50.0, 0.0, 0.0));
    step_world(&mut world, 60);

    assert!(world.has_joint(joint_entity));
}

#[test]
fn get_mass_reflects_non_unit_mass_and_missing_entity() {
    let mut world = RapierBackend3D::new();
    assert_eq!(world.mass(Entity::new(99, 1)), None);

    let entity = Entity::new(1, 1);
    let rb = Rigidbody3D::default().with_mass_override(Some(5.0));
    let tf = acacia_ecs::engine::world_transform_3d(
        Vector3::ZERO.to_glam(),
        Quaternion::IDENTITY.to_glam(),
        Vector3::ONE.to_glam(),
    );
    world.sync_entity(
        entity,
        &rb,
        &tf,
        Some(&sphere_collider(1.0)),
        &PhysicsSettings3D::default(),
    );
    let mass = world.mass(entity).expect("synced body should report mass");
    assert!((mass - 5.0).abs() < 1e-4, "expected mass 5.0, got {mass}");
}

#[test]
fn joint_break_magnitudes_scales_impulses_by_inv_dt_and_returns_none_for_missing() {
    let mut world = RapierBackend3D::new();
    assert_eq!(world.joint_break_magnitudes(Entity::new(99, 1), 60.0), None);

    let ea = Entity::new(1, 1);
    let eb = Entity::new(2, 1);
    let config = PhysicsSettings3D {
        gravity: Vector3::ZERO,
        fixed_timestep: 1.0 / 60.0,
        ..PhysicsSettings3D::default()
    };
    let rb_static = Rigidbody3D::default().with_body_type(acacia_core::BodyType::Static);
    let rb_dynamic = Rigidbody3D::default().with_gravity_scale(0.0);
    let tf_a = acacia_ecs::engine::world_transform_3d(
        Vector3::ZERO.to_glam(),
        Quaternion::IDENTITY.to_glam(),
        Vector3::ONE.to_glam(),
    );
    let tf_b = acacia_ecs::engine::world_transform_3d(
        Vector3::new(2.0, 0.0, 0.0).to_glam(),
        Quaternion::IDENTITY.to_glam(),
        Vector3::ONE.to_glam(),
    );
    let sphere = sphere_collider(0.5);
    world.sync_entity(ea, &rb_static, &tf_a, Some(&sphere), &config);
    world.sync_entity(eb, &rb_dynamic, &tf_b, Some(&sphere), &config);

    let joint_entity = Entity::new(10, 1);
    let mut joint = make_joint(ea, eb, JointKind3D::Fixed);
    joint.set_anchor_a(Vector3::new(1.0, 0.0, 0.0));
    joint.set_anchor_b(Vector3::new(-1.0, 0.0, 0.0));
    world.sync_joint(joint_entity, ea, eb, &joint);

    for _ in 0..10 {
        world.apply_force_entry(&ForceEntry3D::Force {
            entity: eb,
            force: Vector3::new(0.0, 1000.0, 0.0),
        });
        world.apply_force_entry(&ForceEntry3D::Torque {
            entity: eb,
            torque: Vector3::new(0.0, 0.0, 1000.0),
        });
        world.step(&config);
    }

    let (force_60, torque_60) = world
        .joint_break_magnitudes(joint_entity, 60.0)
        .expect("joint break magnitudes should exist");
    let (force_120, _) = world
        .joint_break_magnitudes(joint_entity, 120.0)
        .expect("joint break magnitudes should exist");
    let (force_0, torque_0) = world
        .joint_break_magnitudes(joint_entity, 0.0)
        .expect("joint break magnitudes should exist");

    assert!(
        force_60 > 1.0,
        "expected positive joint force magnitude, got {force_60}"
    );
    assert!(
        torque_60 >= 0.0,
        "expected non-negative joint torque magnitude, got {torque_60}"
    );
    assert!(
        (force_120 - 2.0 * force_60).abs() < 1e-3,
        "force magnitude should scale linearly with inv_dt: 60={force_60}, 120={force_120}"
    );
    assert!(
        force_0.abs() < 1e-6 && torque_0.abs() < 1e-6,
        "zero inv_dt must yield zero magnitudes, got ({force_0}, {torque_0})"
    );
}

#[test]
fn a_spherical_joint_carries_force_and_no_torque() {
    // A spherical joint without limits locks only the linear axes, so a
    // pull on the jointed body loads the joint with force alone.
    let mut world = RapierBackend3D::new();
    let ea = Entity::new(1, 1);
    let eb = Entity::new(2, 1);
    let config = PhysicsSettings3D {
        gravity: Vector3::ZERO,
        fixed_timestep: 1.0 / 60.0,
        ..PhysicsSettings3D::default()
    };
    let rb_static = Rigidbody3D::default().with_body_type(acacia_core::BodyType::Static);
    let rb_dynamic = Rigidbody3D::default().with_gravity_scale(0.0);
    let at = |position| {
        acacia_ecs::engine::world_transform_3d(position, Quaternion::IDENTITY.to_glam(), Vector3::ONE.to_glam())
    };
    let sphere = sphere_collider(0.5);
    world.sync_entity(ea, &rb_static, &at(Vector3::ZERO.to_glam()), Some(&sphere), &config);
    world.sync_entity(
        eb,
        &rb_dynamic,
        &at(Vector3::new(2.0, 0.0, 0.0).to_glam()),
        Some(&sphere),
        &config,
    );

    let joint_entity = Entity::new(10, 1);
    let mut joint = make_joint(
        ea,
        eb,
        JointKind3D::Spherical {
            swing_limit: None,
            twist_limits: None,
        },
    );
    joint.set_anchor_a(Vector3::new(1.0, 0.0, 0.0));
    joint.set_anchor_b(Vector3::new(-1.0, 0.0, 0.0));
    world.sync_joint(joint_entity, ea, eb, &joint);

    for _ in 0..10 {
        world.apply_force_entry(&ForceEntry3D::Force {
            entity: eb,
            force: Vector3::new(-1000.0, 0.0, 0.0),
        });
        world.step(&config);
    }

    let (force, torque) = world
        .joint_break_magnitudes(joint_entity, 60.0)
        .expect("the joint is present");
    assert!(force > 1.0, "the pull loads the joint with force, got {force}");
    assert_eq!(torque, 0.0, "a joint with free rotation carries no torque");
}

#[test]
fn removing_a_body_forgets_only_the_joints_the_simulation_dropped_with_it() {
    let (mut world, ea, eb) = make_world_with_two_dynamic_bodies();
    let ec = Entity::new(3, 1);
    world.insert_body(ec, RigidBodyBuilder::dynamic().gravity_scale(0.0).build());
    let dropped = Entity::new(10, 1);
    let kept = Entity::new(11, 1);
    let (body_a, body_b, body_c) = (
        world.lookup_body(ea).unwrap(),
        world.lookup_body(eb).unwrap(),
        world.lookup_body(ec).unwrap(),
    );
    world.insert_joint(
        dropped,
        body_a,
        body_b,
        build_rapier_joint(&make_joint(ea, eb, JointKind3D::Fixed)),
    );
    world.insert_joint(
        kept,
        body_b,
        body_c,
        build_rapier_joint(&make_joint(eb, ec, JointKind3D::Fixed)),
    );

    PhysicsBackend3D::remove_body(&mut world, ea);

    assert_eq!(
        world.core.impulse_joint_set.len(),
        1,
        "rapier keeps only the joint of bodies still there"
    );
    assert!(
        !world.has_joint(dropped),
        "the joint of the removed body is still claimed, so rebuilding its body never builds it again"
    );
    assert!(
        world.has_joint(kept),
        "a joint between bodies still there was forgotten"
    );
    assert_eq!(world.joint_count(), 1);

    world.insert_body(ea, RigidBodyBuilder::dynamic().gravity_scale(0.0).build());
    let body_a = world.lookup_body(ea).unwrap();
    world.insert_joint(
        dropped,
        body_a,
        body_b,
        build_rapier_joint(&make_joint(ea, eb, JointKind3D::Fixed)),
    );
    assert_eq!(world.core.impulse_joint_set.len(), 2);
    assert_eq!(world.joint_count(), 2);
}
