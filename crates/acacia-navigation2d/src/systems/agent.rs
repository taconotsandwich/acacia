use acacia_app::Time;
use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, FixedTimestep, GlobalTransform2D};
use acacia_navigation_core::NavigationWorld;
use acacia_navigation_core::provider::NavigationQueryProvider;
use acacia_navigation_core::rvo::{RvoAgentParams, RvoAgentRegistry, RvoSimulation};
use glam::Vec2;

use crate::{NavMeshAgent2D, NavPath2D};

const WAYPOINT_ARRIVE_FALLBACK: f32 = 0.25;

/// Runtime query boundary required by 2D agents. The legacy navigation world
/// implements this without exposing its bake or tiled types to this crate.
pub trait NavigationQuery2D {
    fn navmesh_generation_2d(&self, agent_type_id: u32) -> u32;
    fn tiled_navmesh_generation_2d(&self, agent_type_id: u32) -> u64;
    fn find_path_2d(&self, start: Vec2, goal: Vec2, agent_type_id: u32) -> NavPath2D;
}

impl<T> NavigationQuery2D for T
where
    T: NavigationQueryProvider + ?Sized,
{
    fn navmesh_generation_2d(&self, agent_type_id: u32) -> u32 {
        self.navmesh_generation(agent_type_id)
    }

    fn tiled_navmesh_generation_2d(&self, agent_type_id: u32) -> u64 {
        self.tiled_navmesh_generation(agent_type_id)
    }

    fn find_path_2d(&self, start: Vec2, goal: Vec2, agent_type_id: u32) -> NavPath2D {
        self.find_path(
            glam::Vec3::new(start.x, 0.0, start.y),
            glam::Vec3::new(goal.x, 0.0, goal.y),
            agent_type_id,
        )
        .into()
    }
}

pub type AgentQuery2D<'w> = Query<
    'w,
    (
        Entity,
        &'static mut NavMeshAgent2D,
        &'static GlobalTransform2D,
    ),
    Active,
>;

/// Update 2D agent steering before the shared RVO step.
pub fn nav_mesh_agent_system(
    agents: AgentQuery2D<'_>,
    nav_world: Res<NavigationWorld>,
    mut rvo: ResMut<RvoSimulation>,
    mut registry: ResMut<RvoAgentRegistry<NavMeshAgent2D>>,
    time: Res<Time>,
    fixed_timestep: Option<Res<FixedTimestep>>,
) {
    let dt = fixed_timestep
        .as_ref()
        .map(|timestep| timestep.fixed_delta_secs)
        .filter(|delta| *delta > 0.0)
        .unwrap_or_else(|| time.delta_secs())
        .max(0.0);

    update_nav_mesh_agents_2d(agents, &*nav_world, &mut rvo, &mut registry, dt);
}

/// Agents that are no longer active or no longer avoid leave `rvo`.
pub fn update_nav_mesh_agents_2d(
    mut agents: AgentQuery2D<'_>,
    nav_world: &impl NavigationQuery2D,
    rvo: &mut RvoSimulation,
    registry: &mut RvoAgentRegistry<NavMeshAgent2D>,
    dt: f32,
) {
    for (entity, agent, transform) in agents.iter_mut() {
        if agent.avoidance_enabled {
            registry.drive(entity);
            if rvo.get_velocity(entity).is_none() {
                rvo.add_agent(
                    entity,
                    RvoAgentParams {
                        radius: agent.radius.max(0.0),
                        max_speed: agent.speed.max(0.0),
                        max_neighbors: 8,
                        neighbor_distance: 5.0,
                        priority: agent.avoidance_priority,
                    },
                );
            }
        }

        rvo.set_position(entity, transform.position);

        let destination = match agent.destination {
            Some(destination) => destination,
            None => {
                agent.velocity = Vec2::ZERO;
                agent.preferred_velocity = Vec2::ZERO;
                rvo.set_preferred_velocity(entity, Vec2::ZERO);
                continue;
            }
        };

        let current_generation = nav_world.navmesh_generation_2d(agent.agent_type_id);
        let current_tiled_generation = nav_world.tiled_navmesh_generation_2d(agent.agent_type_id);
        let invalidated = agent.path_generation != current_generation
            || (current_tiled_generation != 0
                && agent.last_tiled_generation != current_tiled_generation);
        if invalidated && !agent.path.is_empty() {
            agent.path = NavPath2D::empty();
            agent.waypoint_index = 0;
        }

        if agent.path.is_empty() {
            agent.path =
                nav_world.find_path_2d(transform.position, destination, agent.agent_type_id);
            agent.waypoint_index = 0;
            agent.path_generation = current_generation;
            agent.last_tiled_generation = current_tiled_generation;
            if agent.path.is_empty() {
                agent.velocity = Vec2::ZERO;
                agent.preferred_velocity = Vec2::ZERO;
                rvo.set_preferred_velocity(entity, Vec2::ZERO);
                continue;
            }
        }

        let waypoints = agent.path.waypoints();
        let waypoint_threshold = agent.stopping_distance.max(WAYPOINT_ARRIVE_FALLBACK);
        let last_index = waypoints.len() - 1;

        loop {
            let index = agent.waypoint_index.min(last_index);
            let waypoint = waypoints[index];
            let distance = transform.position.distance(waypoint);
            if index == last_index {
                if distance <= agent.stopping_distance {
                    agent.has_reached = true;
                    agent.velocity = Vec2::ZERO;
                    agent.preferred_velocity = Vec2::ZERO;
                    agent.destination = None;
                    rvo.set_preferred_velocity(entity, Vec2::ZERO);
                }
                break;
            }
            if distance > waypoint_threshold {
                break;
            }
            agent.waypoint_index += 1;
        }

        if agent.has_reached {
            continue;
        }

        let index = agent.waypoint_index.min(last_index);
        let waypoint = waypoints[index];
        let distance = transform.position.distance(waypoint);
        let mut preferred_speed = agent.speed;
        if agent.auto_braking && index == last_index {
            preferred_speed *= (distance / agent.stopping_distance.max(1e-3)).clamp(0.0, 1.0);
        }
        preferred_speed = preferred_speed.max(0.0);

        let direction = if distance > 1e-5 {
            (waypoint - transform.position) / distance
        } else {
            Vec2::ZERO
        };
        let target_velocity = direction * preferred_speed;
        let max_delta = (agent.acceleration * dt).max(0.0);
        let delta = target_velocity - agent.velocity;
        let smoothed = if max_delta > 0.0 && delta.length() > max_delta {
            agent.velocity + delta.normalize() * max_delta
        } else {
            target_velocity
        };
        agent.preferred_velocity = smoothed;
        agent.velocity = smoothed;

        if agent.avoidance_enabled {
            rvo.set_preferred_velocity(entity, smoothed);
        }
    }

    // Agents this system stopped driving leave the shared simulation before
    // the RVO step, so the remaining agents no longer avoid them.
    registry.release_undriven(rvo);
}
