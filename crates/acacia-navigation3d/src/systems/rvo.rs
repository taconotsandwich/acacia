//! RVO step + transform integration system. It runs in
//! `Phase::FixedUpdate` in set `"NavRvoStep"`, immediately after
//! `nav_mesh_agent_system_3d` has produced preferred velocities.

use acacia_app::Time;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Entity, Vector3};
use acacia_ecs::system::param::{Query, Res};
use acacia_ecs::{Active, FixedTimestep, Transform3D};
use acacia_navigation::agent::navigation_delta_secs;
use acacia_navigation::rvo::RvoSimulation;
use glam::{Quat, Vec3};

use crate::Avoidance3D;
use crate::components::NavMeshAgent3D;

pub type RvoAgentQuery3D<'w> = Query<'w, (Entity, &'static mut NavMeshAgent3D, &'static mut Transform3D), Active>;

/// Read 3D avoidance velocities, integrate 3D transforms, and rotate agents
/// to face their velocity.
pub fn rvo_system_3d(
    agents: RvoAgentQuery3D<'_>,
    avoidance: Res<Avoidance3D>,
    time: Res<Time>,
    fixed_timestep: Option<Res<FixedTimestep>>,
) {
    let dt = navigation_delta_secs(&time, fixed_timestep.as_deref());
    integrate_rvo_agents_3d(agents, &avoidance.simulation, dt);
}

/// Integrate 3D agent transforms from an already-stepped RVO simulation.
pub fn integrate_rvo_agents_3d(mut agents: RvoAgentQuery3D<'_>, rvo: &RvoSimulation, dt: f32) {
    for (entity, mut agent, mut transform) in agents.iter_mut() {
        let pending_move = agent.state.take_pending_move();
        if pending_move != Vector3::ZERO {
            let moved = transform.local_position().to_glam() + pending_move.to_glam();
            transform.set_local_position(moved.to_script());
        }

        if agent.on_off_mesh_link || agent.state.has_reached {
            agent.state.velocity = Vector3::ZERO;
            continue;
        }

        if agent.avoidance_enabled
            && let Some(v) = rvo.velocity(entity)
        {
            agent.state.velocity = Vector3::new(v.x, agent.state.velocity.y, v.y);
        }

        let advanced = transform.local_position().to_glam() + agent.state.velocity.to_glam() * dt;
        transform.set_local_position(advanced.to_script());

        let horizontal = Vec3::new(agent.state.velocity.x, 0.0, agent.state.velocity.z);
        if horizontal.length_squared() > 1e-6 {
            let forward = horizontal.normalize();
            let target_yaw = forward.x.atan2(forward.z);
            let target_rot = Quat::from_rotation_y(target_yaw);
            let max_step = agent.angular_speed * dt;
            let new_rot = if max_step <= 0.0 {
                target_rot
            } else {
                let current = transform.local_rotation();
                let angle = angle_between(current.to_glam(), target_rot);
                if angle <= max_step {
                    target_rot
                } else {
                    let t = (max_step / angle).clamp(0.0, 1.0);
                    current.slerp(target_rot.to_script(), t).to_glam()
                }
            };
            transform.set_local_rotation(new_rot.to_script());
        }
    }
}

/// Smallest angular distance (radians) between two unit quaternions.
fn angle_between(a: Quat, b: Quat) -> f32 {
    let dot = a.dot(b).clamp(-1.0, 1.0).abs();
    2.0 * dot.acos()
}

#[cfg(test)]
#[path = "../tests/systems/rvo/mod.rs"]
mod tests;
