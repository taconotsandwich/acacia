use acacia_app::Time;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Entity, Vector2};
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, FixedTimestep, Transform2D};
use acacia_navigation::agent::{navigation_delta_secs, step_angle_toward};
use acacia_navigation::rvo::RvoSimulation;

use crate::NavMeshAgent2D;
use crate::world::Avoidance2D;

pub type RvoAgentQuery2D<'w> = Query<'w, (Entity, &'static mut NavMeshAgent2D, &'static mut Transform2D), Active>;

/// Advance the 2D RVO simulation once after the 2D agent steering update.
pub fn rvo_step_system_2d(
    mut avoidance: ResMut<Avoidance2D>,
    time: Res<Time>,
    fixed_timestep: Option<Res<FixedTimestep>>,
) {
    avoidance
        .simulation
        .step(navigation_delta_secs(&time, fixed_timestep.as_deref()));
}

/// Integrate 2D transforms after the 2D RVO simulation step.
pub fn rvo_system_2d(
    agents: RvoAgentQuery2D<'_>,
    avoidance: Res<Avoidance2D>,
    time: Res<Time>,
    fixed_timestep: Option<Res<FixedTimestep>>,
) {
    let dt = navigation_delta_secs(&time, fixed_timestep.as_deref());
    integrate_rvo_agents_2d(agents, &avoidance.simulation, dt);
}

pub fn integrate_rvo_agents_2d(mut agents: RvoAgentQuery2D<'_>, rvo: &RvoSimulation, dt: f32) {
    for (entity, mut agent, mut transform) in agents.iter_mut() {
        let pending_move = agent.state.take_pending_move();
        if pending_move != Vector2::ZERO {
            let moved = transform.local_position().to_glam() + pending_move.to_glam();
            transform.set_local_position(moved.to_script());
        }

        if agent.state.has_reached {
            agent.state.velocity = Vector2::ZERO;
            continue;
        }

        if agent.avoidance_enabled
            && let Some(velocity) = rvo.velocity(entity)
        {
            agent.state.velocity = velocity.to_script();
        }

        let advanced = transform.local_position().to_glam() + agent.state.velocity.to_glam() * dt;
        transform.set_local_position(advanced.to_script());

        if agent.state.velocity.length_squared() > 1e-6 {
            let target = agent.state.velocity.y.atan2(agent.state.velocity.x);
            let max_step = agent.angular_speed * dt;
            let turned = step_angle_toward(transform.local_rotation(), target, max_step);
            transform.set_local_rotation(turned);
        }
    }
}
