use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, Deactivated, FixedTimestep, IncludeInactive};

use crate::components::Joint3D;
use crate::events::JointBrokenEvent3D;
use crate::resources::{PhysicsConfig3D, PhysicsWorld3D};

/// Insert active joints that are missing from the simulation and take out
/// joints that were disabled or left the active set. A re-enabled joint is
/// missing again, so the same pass puts it back.
pub fn joint_sync(
    query: Query<(Entity, &Joint3D), Active>,
    deactivated: Query<Entity, IncludeInactive, Deactivated<Joint3D>>,
    mut physics_world: ResMut<PhysicsWorld3D>,
) {
    for (_, entity) in deactivated.iter() {
        physics_world.remove_joint(entity);
    }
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
    config: Res<PhysicsConfig3D>,
    fixed_timestep: Option<Res<FixedTimestep>>,
) {
    let dt = config.fixed_update_delta(fixed_timestep.as_deref());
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
