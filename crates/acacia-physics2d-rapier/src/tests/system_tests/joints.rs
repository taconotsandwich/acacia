//! Live-world joint tests relocated from `acacia_physics2d::systems::joints`.
//! They build real rapier joints in a `RapierBackend2D`, so they belong to the
//! backend crate. The pure routing logic of `joint_sync_2d` /
//! `joint_break_check_2d` stays in the API crate's systems module.

use acacia_core::Entity;
use glam::Vec2;
use rapier2d::prelude::*;

use acacia_physics_core::JointMotor;

use acacia_physics2d::PhysicsBackend2D;
use acacia_physics2d::components::{Joint2D, JointType2D, WorldId2D};

use crate::backend::RapierBackend2D;
use crate::backend::builders::build_rapier_joint_2d;

fn world_with_two_bodies() -> (RapierBackend2D, Entity, Entity) {
    let mut w = RapierBackend2D::new();
    let ea = Entity::new(1, 1);
    let eb = Entity::new(2, 1);
    let body_a = RigidBodyBuilder::dynamic()
        .translation(Vector::new(0.0, 0.0))
        .gravity_scale(0.0)
        .build();
    let body_b = RigidBodyBuilder::dynamic()
        .translation(Vector::new(2.0, 0.0))
        .gravity_scale(0.0)
        .build();
    let ha = w.core.rigid_body_set.insert(body_a);
    let hb = w.core.rigid_body_set.insert(body_b);
    w.core.entity_to_body.insert(ea, ha);
    w.core.body_to_entity.insert(ha, ea);
    w.core.entity_to_body.insert(eb, hb);
    w.core.body_to_entity.insert(hb, eb);
    (w, ea, eb)
}

fn make_joint(body_a: Entity, body_b: Entity, joint_type: JointType2D) -> Joint2D {
    Joint2D {
        body_a,
        body_b,
        joint_type,
        anchor_a: Vec2::ZERO,
        anchor_b: Vec2::ZERO,
        break_force: None,
        break_torque: None,
        enable_collision: false,
        broken: false,
    }
}

#[test]
fn fixed_joint_inserts() {
    let (mut w, ea, eb) = world_with_two_bodies();
    let je = Entity::new(10, 1);
    let j = make_joint(ea, eb, JointType2D::Fixed);
    let rj = build_rapier_joint_2d(&j);
    let ha = w.lookup_body(ea).unwrap();
    let hb = w.lookup_body(eb).unwrap();
    w.insert_joint(je, ha, hb, rj);
    assert!(w.has_joint(je));
    assert_eq!(w.joint_count(), 1);
}

#[test]
fn revolute_joint_inserts() {
    let (mut w, ea, eb) = world_with_two_bodies();
    let je = Entity::new(10, 1);
    let j = make_joint(
        ea,
        eb,
        JointType2D::Revolute {
            limits: Some((-1.0, 1.0)),
            motor: None,
        },
    );
    let rj = build_rapier_joint_2d(&j);
    let ha = w.lookup_body(ea).unwrap();
    let hb = w.lookup_body(eb).unwrap();
    w.insert_joint(je, ha, hb, rj);
    assert!(w.has_joint(je));
}

#[test]
fn prismatic_joint_inserts() {
    let (mut w, ea, eb) = world_with_two_bodies();
    let je = Entity::new(10, 1);
    let j = make_joint(
        ea,
        eb,
        JointType2D::Prismatic {
            axis: Vec2::new(1.0, 0.0),
            limits: Some((0.0, 5.0)),
            motor: None,
        },
    );
    let rj = build_rapier_joint_2d(&j);
    let ha = w.lookup_body(ea).unwrap();
    let hb = w.lookup_body(eb).unwrap();
    w.insert_joint(je, ha, hb, rj);
    assert!(w.has_joint(je));
}

#[test]
fn distance_joint_inserts() {
    let (mut w, ea, eb) = world_with_two_bodies();
    let je = Entity::new(10, 1);
    let j = make_joint(ea, eb, JointType2D::Distance { max_distance: 5.0 });
    let rj = build_rapier_joint_2d(&j);
    let ha = w.lookup_body(ea).unwrap();
    let hb = w.lookup_body(eb).unwrap();
    w.insert_joint(je, ha, hb, rj);
    assert!(w.has_joint(je));
}

#[test]
fn spring_joint_inserts() {
    let (mut w, ea, eb) = world_with_two_bodies();
    let je = Entity::new(10, 1);
    let j = make_joint(
        ea,
        eb,
        JointType2D::Spring {
            rest_length: 1.0,
            stiffness: 100.0,
            damping: 5.0,
        },
    );
    let rj = build_rapier_joint_2d(&j);
    let ha = w.lookup_body(ea).unwrap();
    let hb = w.lookup_body(eb).unwrap();
    w.insert_joint(je, ha, hb, rj);
    assert!(w.has_joint(je));
}

#[test]
fn revolute_with_motor_inserts() {
    let (mut w, ea, eb) = world_with_two_bodies();
    let je = Entity::new(10, 1);
    let j = make_joint(
        ea,
        eb,
        JointType2D::Revolute {
            limits: None,
            motor: Some(JointMotor {
                target_velocity: 1.0,
                target_position: 0.0,
                stiffness: 0.0,
                damping: 10.0,
                max_force: 1000.0,
            }),
        },
    );
    let rj = build_rapier_joint_2d(&j);
    let ha = w.lookup_body(ea).unwrap();
    let hb = w.lookup_body(eb).unwrap();
    w.insert_joint(je, ha, hb, rj);
    assert!(w.has_joint(je));
}

#[test]
fn joint_removal() {
    let (mut w, ea, eb) = world_with_two_bodies();
    let je = Entity::new(10, 1);
    let j = make_joint(ea, eb, JointType2D::Fixed);
    let rj = build_rapier_joint_2d(&j);
    let ha = w.lookup_body(ea).unwrap();
    let hb = w.lookup_body(eb).unwrap();
    w.insert_joint(je, ha, hb, rj);
    assert_eq!(w.joint_count(), 1);
    w.remove_joint(je);
    assert_eq!(w.joint_count(), 0);
}

#[test]
fn worlds_id_unused_silences_unused_import() {
    // Touch WorldId2D so the import is not flagged when tests are compiled
    // in isolation.
    let _ = WorldId2D(0);
}

#[test]
fn fixed_joint_impulses_populated_under_continuous_force() {
    // Sanity: rapier2d 0.32 only writes back non-zero `ImpulseJoint::
    // impulses` when the joint is solving against a sustained external
    // load — `set_linvel` per step is overwritten by the velocity
    // integration before the joint constraint solves. A continuous
    // `add_force` per step does produce non-zero impulses, which the
    // break-check system reads to detect threshold crossings.
    let (mut w, ea, eb) = world_with_two_bodies();
    let _ = w.core.collider_set.insert_with_parent(
        ColliderBuilder::ball(0.5).density(1.0).build(),
        w.lookup_body(ea).unwrap(),
        &mut w.core.rigid_body_set,
    );
    let _ = w.core.collider_set.insert_with_parent(
        ColliderBuilder::ball(0.5).density(1.0).build(),
        w.lookup_body(eb).unwrap(),
        &mut w.core.rigid_body_set,
    );

    let je = Entity::new(10, 1);
    let mut fixed = FixedJoint::new();
    fixed.set_local_anchor1(Vector::new(0.5, 0.0));
    fixed.set_local_anchor2(Vector::new(-0.5, 0.0));
    let ha = w.lookup_body(ea).unwrap();
    let hb = w.lookup_body(eb).unwrap();
    w.insert_joint(je, ha, hb, fixed.data);

    w.core.integration_parameters.dt = 1.0 / 60.0;
    for _ in 0..30 {
        // Continuous force on body_b only — body_a is dragged via the joint.
        w.core
            .rigid_body_set
            .get_mut(hb)
            .unwrap()
            .add_force(Vector::new(1000.0, 0.0), true);
        w.step_simulation(1.0 / 60.0, Vec2::ZERO);
    }
    let handle = w.lookup_joint(je).unwrap();
    let imp = w.core.impulse_joint_set.get(handle).unwrap().impulses;
    let mag = (imp.x * imp.x + imp.y * imp.y).sqrt();
    assert!(
        mag > 0.0,
        "fixed joint under continuous force should have non-zero impulses, got ({}, {}, {})",
        imp.x,
        imp.y,
        imp.z
    );
}
