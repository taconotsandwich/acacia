//! RVO step + transform integration system. Per spec §5 it runs in
//! `Phase::FixedUpdate` in set `"NavRvoStep"`, immediately after
//! `nav_mesh_agent_system` has produced preferred velocities.

use acacia_app::Time;
use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, FixedTimestep, LocalTransform2D, LocalTransform3D};
use glam::{Quat, Vec3};

use crate::components::{NavMeshAgent2D, NavMeshAgent3D};
use crate::rvo::RvoSimulation;

/// Advance the RVO simulation, read avoidance-adjusted velocities back into
/// each agent, integrate transforms, and rotate the agent to face its
/// velocity (clamped by `angular_speed`).
pub fn rvo_system(
    mut agents: Query<(Entity, &mut NavMeshAgent3D, &mut LocalTransform3D), Active>,
    mut agents_2d: Query<(Entity, &mut NavMeshAgent2D, &mut LocalTransform2D), Active>,
    mut rvo: ResMut<RvoSimulation>,
    time: Res<Time>,
    fixed_timestep: Option<Res<FixedTimestep>>,
) {
    let dt = fixed_timestep
        .as_ref()
        .map(|fs| fs.fixed_delta_secs)
        .filter(|d| *d > 0.0)
        .unwrap_or_else(|| time.delta_secs())
        .max(0.0);

    // Single avoidance step shared across all agents. `step` is a no-op
    // when the simulation has no agents.
    rvo.step(dt);

    for (entity, agent, transform) in agents.iter_mut() {
        // Agents pinned on an off-mesh link sit still; gameplay code is
        // expected to teleport / animate them externally.
        if agent.on_off_mesh_link {
            agent.velocity = Vec3::ZERO;
            continue;
        }
        if agent.has_reached {
            agent.velocity = Vec3::ZERO;
            continue;
        }

        // Read the avoidance-adjusted velocity (or fall through to the
        // preferred velocity for agents that opted out of RVO).
        if agent.avoidance_enabled {
            if let Some(v) = rvo.get_velocity(entity) {
                agent.velocity = Vec3::new(v.x, agent.velocity.y, v.y);
            }
        }

        // Integrate position. Y component is taken from `agent.velocity.y`
        // which is currently always zero (the agent system computes a
        // flat XZ velocity); this keeps the door open for future stairs /
        // off-mesh-link traversal that wants vertical motion.
        let dxyz = agent.velocity * dt;
        transform.position += dxyz;

        // Rotate to face the velocity direction, clamping by angular_speed.
        let horizontal = Vec3::new(agent.velocity.x, 0.0, agent.velocity.z);
        if horizontal.length_squared() > 1e-6 {
            let forward = horizontal.normalize();
            // Treat -Z as the rest forward direction. The yaw is atan2
            // around the Y axis; we pre-rotate by pi so that velocity
            // along +Z faces the same way the navmesh corridor extends.
            let target_yaw = forward.x.atan2(forward.z);
            let target_rot = Quat::from_rotation_y(target_yaw);
            let max_step = agent.angular_speed * dt;
            let new_rotation = if max_step <= 0.0 {
                target_rot
            } else {
                let current = transform.rotation;
                let angle = angle_between(current, target_rot);
                if angle <= max_step {
                    target_rot
                } else {
                    let t = (max_step / angle).clamp(0.0, 1.0);
                    current.slerp(target_rot, t)
                }
            };
            transform.rotation = new_rotation;
        }
    }

    for (entity, agent, transform) in agents_2d.iter_mut() {
        if agent.has_reached {
            agent.velocity = glam::Vec2::ZERO;
            continue;
        }

        if agent.avoidance_enabled {
            if let Some(v) = rvo.get_velocity(entity) {
                agent.velocity = v;
            }
        }

        transform.position += agent.velocity * dt;

        if agent.velocity.length_squared() > 1e-6 {
            let target = agent.velocity.y.atan2(agent.velocity.x);
            let max_step = agent.angular_speed * dt;
            let delta = shortest_angle_delta(transform.rotation, target);
            if max_step <= 0.0 || delta.abs() <= max_step {
                transform.rotation = target;
            } else {
                transform.rotation += delta.signum() * max_step;
            }
        }
    }
}

/// Smallest angular distance (radians) between two unit quaternions.
fn angle_between(a: Quat, b: Quat) -> f32 {
    let dot = a.dot(b).clamp(-1.0, 1.0).abs();
    2.0 * dot.acos()
}

fn shortest_angle_delta(current: f32, target: f32) -> f32 {
    let mut delta = target - current;
    while delta > std::f32::consts::PI {
        delta -= std::f32::consts::TAU;
    }
    while delta < -std::f32::consts::PI {
        delta += std::f32::consts::TAU;
    }
    delta
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angle_between_identical_quats_is_zero() {
        let q = Quat::from_rotation_y(0.5);
        assert!(angle_between(q, q).abs() < 1e-5);
    }

    #[test]
    fn angle_between_opposite_yaw_is_pi() {
        let a = Quat::IDENTITY;
        let b = Quat::from_rotation_y(std::f32::consts::PI);
        let angle = angle_between(a, b);
        assert!((angle - std::f32::consts::PI).abs() < 1e-4);
    }
}
