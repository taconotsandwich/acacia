//! Sync `Joint2D` components into the per-world backend joints and detect joint
//! breaks after each physics step. Mirrors
//! `crates/acacia-physics3d/src/systems/joints.rs` for the 2D world.
//!
//! Routing: a joint lives in the same `WorldId2D` as its `body_a` /
//! `body_b`. If the two bodies live in different worlds we drop the joint
//! with a warning — joints between worlds are not supported.

use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, Deactivated, FixedTimestep, IncludeInactive};

use crate::components::{Joint2D, Rigidbody2D, WorldId2D};
use crate::events::JointBrokenEvent2D;
use crate::resources::{PhysicsRoutingCache2D, PhysicsSettings2D, PhysicsWorlds2D};

/// Insert a backend joint for every `Joint2D` entity that doesn't yet have one.
/// Skips when either body has not been synced yet (the next tick retries) and
/// when the joint is already broken. A joint that was disabled or whose entity
/// went inactive leaves the simulation; it is inserted again once it is active.
pub fn joint_sync_2d(
    joints: Query<(Entity, &Joint2D), Active>,
    deactivated: Query<Entity, IncludeInactive, Deactivated<Joint2D>>,
    bodies: Query<(Entity, &Rigidbody2D), Active>,
    mut routing: ResMut<PhysicsRoutingCache2D>,
    mut worlds: ResMut<PhysicsWorlds2D>,
) {
    for (_, entity) in deactivated.iter() {
        for (_, world) in worlds.iter_mut() {
            world.remove_joint(entity);
        }
    }

    routing.body_world.clear();
    routing
        .body_world
        .extend(bodies.iter().map(|(e, rb)| (e, WorldId2D(rb.world_id()))));

    for (entity, joint) in joints.iter() {
        if joint.broken() {
            continue;
        }
        let world_a = match routing.body_world.get(&joint.body_a()) {
            Some(w) => *w,
            None => continue, // body_a not synced yet
        };
        let world_b = match routing.body_world.get(&joint.body_b()) {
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
        // No-op when a joint already exists for the entity or either body has
        // not been inserted into the backend this tick.
        w.sync_joint(entity, joint.body_a(), joint.body_b(), joint);
    }
}

/// After the physics step, read each tracked joint's constraint impulses and
/// break it if its configured force / torque threshold was exceeded. Mirrors
/// the 3D `joint_break_check_3d` (impulse / dt as the force estimate).
pub fn joint_break_check_2d(
    mut joints: Query<(Entity, &mut Joint2D), Active>,
    bodies: Query<(Entity, &Rigidbody2D), Active>,
    mut routing: ResMut<PhysicsRoutingCache2D>,
    mut worlds: ResMut<PhysicsWorlds2D>,
    config: Res<PhysicsSettings2D>,
    fixed_timestep: Option<Res<FixedTimestep>>,
) {
    let dt = config.fixed_update_delta(fixed_timestep.as_deref());
    if dt <= 0.0 {
        return;
    }
    let inv_dt = 1.0 / dt;

    routing.body_world.clear();
    routing
        .body_world
        .extend(bodies.iter().map(|(e, rb)| (e, WorldId2D(rb.world_id()))));

    for (entity, mut joint) in joints.iter_mut() {
        if joint.broken() {
            continue;
        }
        if joint.break_force().is_none() && joint.break_torque().is_none() {
            continue;
        }
        let world_id = match routing.body_world.get(&joint.body_a()) {
            Some(w) => *w,
            None => continue,
        };
        let Some(w) = worlds.get_mut(world_id) else {
            continue;
        };
        let Some((force_mag, torque_mag)) = w.joint_break_magnitudes(entity, inv_dt) else {
            continue;
        };

        let exceeded =
            acacia_physics_core::evaluate_joint_break(joint.break_force(), joint.break_torque(), force_mag, torque_mag);

        if exceeded {
            w.remove_joint(entity);
            acacia_physics_core::engine::break_joint(&mut *joint);
            w.pending_joint_broken_events.push(JointBrokenEvent2D {
                joint_entity: entity,
                body_a: joint.body_a(),
                body_b: joint.body_b(),
                breaking_force: force_mag,
                breaking_torque: torque_mag,
            });
        }
    }
}
