use acacia_app::Time;
use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res};
use acacia_ecs::{Active, FixedTimestep, LocalTransform2D};
use acacia_navigation_core::rvo::RvoSimulation;
use glam::Vec2;

use crate::NavMeshAgent2D;

pub type RvoAgentQuery2D<'w> = Query<
    'w,
    (
        Entity,
        &'static mut NavMeshAgent2D,
        &'static mut LocalTransform2D,
    ),
    Active,
>;

/// Integrate 2D transforms after the shared RVO simulation step.
pub fn rvo_system(
    agents: RvoAgentQuery2D<'_>,
    rvo: Res<RvoSimulation>,
    time: Res<Time>,
    fixed_timestep: Option<Res<FixedTimestep>>,
) {
    let dt = fixed_timestep
        .as_ref()
        .map(|timestep| timestep.fixed_delta_secs)
        .filter(|delta| *delta > 0.0)
        .unwrap_or_else(|| time.delta_secs())
        .max(0.0);

    integrate_rvo_agents_2d(agents, &rvo, dt);
}

pub fn integrate_rvo_agents_2d(mut agents: RvoAgentQuery2D<'_>, rvo: &RvoSimulation, dt: f32) {
    for (entity, agent, transform) in agents.iter_mut() {
        if agent.has_reached {
            agent.velocity = Vec2::ZERO;
            continue;
        }

        if agent.avoidance_enabled {
            if let Some(velocity) = rvo.get_velocity(entity) {
                agent.velocity = velocity;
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
