//! Sync `Joint2D` components into the per-world rapier `ImpulseJointSet` and
//! detect joint breaks after each physics step. Mirrors
//! `crates/acacia-physics/src/systems/joints.rs` for the 2D world.
//!
//! Routing: a joint lives in the same `World2DId` as its `body_a` /
//! `body_b`. If the two bodies live in different worlds we drop the joint
//! with a warning — joints between worlds are not supported.

use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::Active;
use glam::Vec2;
use rapier2d::prelude::*;

use crate::components::{Joint2D, JointType2D, Rigidbody2D};
use crate::events::JointBreakEvent2D;
use crate::resources::{Physics2DConfig, Physics2DRoutingCache, PhysicsWorlds2D};

/// Insert a rapier joint for every `Joint2D` entity that doesn't yet have one.
/// Skips when either body has not been synced yet (the next tick retries) and
/// when the joint is already broken.
pub fn joint_sync_2d(
    joints: Query<(Entity, &Joint2D), Active>,
    bodies: Query<(Entity, &Rigidbody2D), Active>,
    mut routing: ResMut<Physics2DRoutingCache>,
    mut worlds: ResMut<PhysicsWorlds2D>,
) {
    routing.body_world.clear();
    routing
        .body_world
        .extend(bodies.iter().map(|(e, rb)| (e, rb.world)));

    for (entity, joint) in joints.iter() {
        if joint.broken {
            continue;
        }
        let world_a = match routing.body_world.get(&joint.body_a) {
            Some(w) => *w,
            None => continue, // body_a not synced yet
        };
        let world_b = match routing.body_world.get(&joint.body_b) {
            Some(w) => *w,
            None => continue, // body_b not synced yet
        };
        if world_a != world_b {
            tracing::warn!(
                "Joint2D entity {:?} connects bodies in different 2D worlds ({:?} != {:?}); skipping",
                entity,
                world_a,
                world_b
            );
            continue;
        }

        let w = worlds.get_or_default(world_a);
        if w.has_joint(entity) {
            continue;
        }
        let body_a_handle = match w.lookup_body(joint.body_a) {
            Some(h) => h,
            None => continue, // body not yet inserted in rapier this tick
        };
        let body_b_handle = match w.lookup_body(joint.body_b) {
            Some(h) => h,
            None => continue,
        };

        let mut rapier_joint = build_rapier_joint_2d(joint);
        rapier_joint.contacts_enabled = joint.enable_collision;
        w.insert_joint(entity, body_a_handle, body_b_handle, rapier_joint);
    }
}

/// After the physics step, read each tracked joint's constraint impulses and
/// break it if its configured force / torque threshold was exceeded. Mirrors
/// the 3D `joint_break_check` (impulse / dt as the force estimate).
pub fn joint_break_check_2d(
    mut joints: Query<(Entity, &mut Joint2D), Active>,
    bodies: Query<(Entity, &Rigidbody2D), Active>,
    mut routing: ResMut<Physics2DRoutingCache>,
    mut worlds: ResMut<PhysicsWorlds2D>,
    config: Res<Physics2DConfig>,
) {
    let dt = config.validated().fixed_timestep;
    if dt <= 0.0 {
        return;
    }
    let inv_dt = 1.0 / dt;

    routing.body_world.clear();
    routing
        .body_world
        .extend(bodies.iter().map(|(e, rb)| (e, rb.world)));

    for (entity, joint) in joints.iter_mut() {
        if joint.broken {
            continue;
        }
        if joint.break_force.is_none() && joint.break_torque.is_none() {
            continue;
        }
        let world_id = match routing.body_world.get(&joint.body_a) {
            Some(w) => *w,
            None => continue,
        };
        let Some(w) = worlds.get_mut(world_id) else {
            continue;
        };
        let Some(handle) = w.lookup_joint(entity) else {
            continue;
        };
        let Some(impulse_joint) = w.impulse_joint_set.get(handle) else {
            continue;
        };

        // 2D `SpatialVector` is `Vec3` = [lin_x, lin_y, ang_z].
        let impulses = impulse_joint.impulses;
        let force_mag = Vec2::new(impulses.x, impulses.y).length() * inv_dt;
        let torque_mag = impulses.z.abs() * inv_dt;

        let exceeded = joint.break_force.is_some_and(|bf| force_mag > bf)
            || joint.break_torque.is_some_and(|bt| torque_mag > bt);

        if exceeded {
            w.remove_joint(entity);
            joint.broken = true;
            w.pending_joint_break_events.push(JointBreakEvent2D {
                joint_entity: entity,
                body_a: joint.body_a,
                body_b: joint.body_b,
                breaking_force: force_mag,
                breaking_torque: torque_mag,
            });
        }
    }
}

/// Translate a `Joint2D` into a rapier `GenericJoint`. Maps:
/// - `Fixed` → `FixedJoint`
/// - `Revolute` → `RevoluteJoint` (Z-axis hinge, no axis parameter in 2D)
/// - `Prismatic` → `PrismaticJoint` with the configured local axis
/// - `Distance` → `RopeJoint` (max-distance constraint)
/// - `Spring` → `SpringJoint`
fn build_rapier_joint_2d(joint: &Joint2D) -> GenericJoint {
    let anchor_a = joint.anchor_a;
    let anchor_b = joint.anchor_b;

    match &joint.joint_type {
        JointType2D::Fixed => {
            let mut j = FixedJoint::new();
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            j.data
        }
        JointType2D::Revolute { limits, motor } => {
            let mut j = RevoluteJoint::new();
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            if let Some((min, max)) = limits {
                j.set_limits([*min, *max]);
            }
            if let Some(m) = motor {
                j.set_motor(m.target_position, m.target_velocity, m.stiffness, m.damping);
                j.set_motor_max_force(m.max_force);
            }
            j.data
        }
        JointType2D::Prismatic {
            axis,
            limits,
            motor,
        } => {
            let mut j = PrismaticJoint::new(*axis);
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            if let Some((min, max)) = limits {
                j.set_limits([*min, *max]);
            }
            if let Some(m) = motor {
                j.set_motor(m.target_position, m.target_velocity, m.stiffness, m.damping);
                j.set_motor_max_force(m.max_force);
            }
            j.data
        }
        JointType2D::Distance { max_distance } => {
            let mut j = RopeJoint::new(*max_distance);
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            j.data
        }
        JointType2D::Spring {
            rest_length,
            stiffness,
            damping,
        } => {
            let mut j = SpringJoint::new(*rest_length, *stiffness, *damping);
            j.set_local_anchor1(anchor_a);
            j.set_local_anchor2(anchor_b);
            j.data
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::{JointMotor2D, JointType2D, World2DId};
    use crate::resources::PhysicsWorld2D;

    fn world_with_two_bodies() -> (PhysicsWorld2D, Entity, Entity) {
        let mut w = PhysicsWorld2D::new(Vec2::ZERO);
        let ea = Entity::new(1, 1);
        let eb = Entity::new(2, 1);
        let body_a = RigidBodyBuilder::dynamic()
            .translation(Vec2::new(0.0, 0.0))
            .gravity_scale(0.0)
            .build();
        let body_b = RigidBodyBuilder::dynamic()
            .translation(Vec2::new(2.0, 0.0))
            .gravity_scale(0.0)
            .build();
        let ha = w.rigid_body_set.insert(body_a);
        let hb = w.rigid_body_set.insert(body_b);
        w.entity_to_body.insert(ea, ha);
        w.body_to_entity.insert(ha, ea);
        w.entity_to_body.insert(eb, hb);
        w.body_to_entity.insert(hb, eb);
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
                motor: Some(JointMotor2D {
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
        // Touch World2DId so the import is not flagged when tests are compiled
        // in isolation.
        let _ = World2DId(0);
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
        let _ = w.collider_set.insert_with_parent(
            ColliderBuilder::ball(0.5).density(1.0).build(),
            w.lookup_body(ea).unwrap(),
            &mut w.rigid_body_set,
        );
        let _ = w.collider_set.insert_with_parent(
            ColliderBuilder::ball(0.5).density(1.0).build(),
            w.lookup_body(eb).unwrap(),
            &mut w.rigid_body_set,
        );

        let je = Entity::new(10, 1);
        let mut fixed = FixedJoint::new();
        fixed.set_local_anchor1(Vec2::new(0.5, 0.0));
        fixed.set_local_anchor2(Vec2::new(-0.5, 0.0));
        let ha = w.lookup_body(ea).unwrap();
        let hb = w.lookup_body(eb).unwrap();
        w.insert_joint(je, ha, hb, fixed.data);

        w.integration_parameters.dt = 1.0 / 60.0;
        for _ in 0..30 {
            // Continuous force on body_b only — body_a is dragged via the joint.
            w.rigid_body_set
                .get_mut(hb)
                .unwrap()
                .add_force(Vec2::new(1000.0, 0.0), true);
            w.step(1.0 / 60.0);
        }
        let handle = w.lookup_joint(je).unwrap();
        let imp = w.impulse_joint_set.get(handle).unwrap().impulses;
        let mag = (imp.x * imp.x + imp.y * imp.y).sqrt();
        assert!(
            mag > 0.0,
            "fixed joint under continuous force should have non-zero impulses, got ({}, {}, {})",
            imp.x,
            imp.y,
            imp.z
        );
    }
}
