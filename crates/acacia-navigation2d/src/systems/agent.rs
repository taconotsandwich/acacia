use acacia_app::Time;
use acacia_core::Entity;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, FixedTimestep, WorldTransform2D};
use acacia_navigation::agent::{
    advance_agent_waypoints, auto_braking_speed, navigation_delta_secs, steer_agent_velocity, stop_agent,
    sync_rvo_agent,
};
use acacia_navigation::rvo::{RvoAgentRegistry, RvoSimulation};
use glam::Vec2;

use crate::world::{Avoidance2D, NavigationWorld2D};
use crate::{NavMeshAgent2D, NavPath2D};

pub type AgentQuery2D<'w> = Query<'w, (Entity, &'static mut NavMeshAgent2D, &'static WorldTransform2D), Active>;

/// Update 2D agent steering before the 2D RVO step.
pub fn nav_mesh_agent_system_2d(
    agents: AgentQuery2D<'_>,
    nav_world: Res<NavigationWorld2D>,
    mut avoidance: ResMut<Avoidance2D>,
    time: Res<Time>,
    fixed_timestep: Option<Res<FixedTimestep>>,
) {
    let dt = navigation_delta_secs(&time, fixed_timestep.as_deref());
    let Avoidance2D { simulation, registry } = &mut *avoidance;
    update_nav_mesh_agents_2d(agents, &nav_world, simulation, registry, dt);
}

/// Agents that are no longer active or no longer avoid leave `rvo`.
pub fn update_nav_mesh_agents_2d(
    mut agents: AgentQuery2D<'_>,
    nav_world: &NavigationWorld2D,
    rvo: &mut RvoSimulation,
    registry: &mut RvoAgentRegistry,
    dt: f32,
) {
    for (entity, mut agent, transform) in agents.iter_mut() {
        sync_rvo_agent(
            entity,
            rvo,
            registry,
            agent.avoidance_enabled,
            agent.radius,
            agent.speed,
            agent.avoidance_priority,
            transform.position().to_glam(),
        );

        let destination = match agent.state.destination {
            Some(destination) => destination,
            None => {
                stop_agent(&mut agent.state, entity, rvo);
                continue;
            }
        };

        let current_generation = nav_world.nav_mesh_generation(agent.agent_type_id);
        if agent.state.path_generation != current_generation && !agent.state.path.is_empty() {
            agent.state.path = NavPath2D::empty();
            agent.state.waypoint_index = 0;
        }

        if agent.state.path.is_empty() {
            agent.state.path = nav_world.find_path(transform.position().to_glam(), destination, agent.agent_type_id);
            agent.state.waypoint_index = 0;
            agent.state.path_generation = current_generation;
            if agent.state.path.is_empty() {
                stop_agent(&mut agent.state, entity, rvo);
                continue;
            }
        }

        let stopping_distance = agent.stopping_distance;
        if advance_agent_waypoints(
            &mut agent.state,
            transform.position().to_glam(),
            stopping_distance,
            entity,
            rvo,
            Vec2::distance,
        ) {
            continue;
        }

        let waypoints = agent.state.path.waypoints();
        let last_index = waypoints.len() - 1;
        let index = agent.state.waypoint_index.min(last_index);
        let waypoint = waypoints[index];
        let distance = transform.position().distance(waypoint.to_script());
        let preferred_speed = auto_braking_speed(
            agent.speed,
            distance,
            agent.stopping_distance,
            agent.auto_braking,
            index == last_index,
        );
        let direction = if distance > 1e-5 {
            (waypoint - transform.position().to_glam()) / distance
        } else {
            Vec2::ZERO
        };
        let acceleration = agent.acceleration;
        steer_agent_velocity(&mut agent.state, direction * preferred_speed, acceleration, dt);

        if agent.avoidance_enabled {
            rvo.set_preferred_velocity(entity, agent.state.preferred_velocity);
        }
    }

    // Agents this system stopped driving leave the simulation before the RVO
    // step, so the remaining agents no longer avoid them.
    registry.release_undriven(rvo);
}
