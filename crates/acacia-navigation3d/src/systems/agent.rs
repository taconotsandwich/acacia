//! Agent steering system. Implements path resolution, waypoint advancement,
//! off-mesh-link detection, and preferred-velocity computation. The system
//! runs in `Phase::FixedUpdate` in set `"NavAgentUpdate"`, between
//! `"NavObstacleCarve"` and `"NavRvoStep"`.

use acacia_app::Time;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Entity, Vector3};
use acacia_ecs::system::param::{EventWriter, Query, Res, ResMut};
use acacia_ecs::{Active, FixedTimestep, WorldTransform3D};
use acacia_navigation::agent::{
    advance_agent_waypoints, auto_braking_speed, navigation_delta_secs, steer_agent_velocity, stop_agent,
    sync_rvo_agent,
};
use acacia_navigation::rvo::{RvoAgentRegistry, RvoSimulation};
use glam::{Vec2, Vec3};

use crate::NavPath3D;
use crate::components::NavMeshAgent3D;
use crate::events::OffMeshLinkTraversal;
use crate::off_mesh_link::OffMeshLink;
use crate::resources::{Avoidance3D, NavigationWorld3D};

/// Distance threshold for off-mesh-link start detection. The agent enters
/// the link as soon as it is within this radius of the link's start point.
const OFF_MESH_LINK_TRIGGER_RADIUS: f32 = 0.5;

pub type AgentQuery3D<'w> = Query<'w, (Entity, &'static mut NavMeshAgent3D, &'static WorldTransform3D), Active>;

/// Updates agent paths, steers each agent toward its next waypoint, fires
/// off-mesh-link events when relevant, and publishes a preferred velocity
/// into the RVO simulation. The actual avoidance step and transform
/// integration happen in [`crate::systems::rvo::rvo_system_3d`].
#[allow(clippy::too_many_arguments)]
pub fn nav_mesh_agent_system_3d(
    agents: AgentQuery3D<'_>,
    links: Query<&OffMeshLink, Active>,
    nav_world: Res<NavigationWorld3D>,
    mut avoidance: ResMut<Avoidance3D>,
    time: Res<Time>,
    fixed_timestep: Option<Res<FixedTimestep>>,
    mut events: EventWriter<OffMeshLinkTraversal>,
) {
    let dt = navigation_delta_secs(&time, fixed_timestep.as_deref());
    let Avoidance3D { simulation, registry } = &mut *avoidance;
    update_nav_mesh_agents_3d(agents, links, &nav_world, simulation, registry, dt, &mut events);
}

/// Update 3D agents without owning the schedule-level resource parameters.
/// Agents that are no longer active or no longer avoid leave `rvo`.
pub fn update_nav_mesh_agents_3d(
    mut agents: AgentQuery3D<'_>,
    links: Query<&OffMeshLink, Active>,
    nav_world: &NavigationWorld3D,
    rvo: &mut RvoSimulation,
    registry: &mut RvoAgentRegistry,
    dt: f32,
    events: &mut EventWriter<OffMeshLinkTraversal>,
) {
    let component_links: Vec<OffMeshLink> = links.iter().cloned().collect();

    for (entity, mut agent, transform) in agents.iter_mut() {
        sync_rvo_agent(
            entity,
            rvo,
            registry,
            agent.avoidance_enabled,
            agent.radius,
            agent.speed,
            agent.avoidance_priority,
            Vec2::new(transform.position().x, transform.position().z),
        );

        if agent.on_off_mesh_link {
            stop_agent(&mut agent.state, entity, rvo);
            continue;
        }

        let destination = match agent.state.destination {
            Some(d) => d,
            None => {
                stop_agent(&mut agent.state, entity, rvo);
                continue;
            }
        };

        let current_generation = nav_world.nav_mesh_generation(agent.agent_type_id);
        let current_tiled_generation = nav_world
            .tiled_nav_mesh(agent.agent_type_id)
            .map(|tiled| tiled.generation())
            .unwrap_or(0);
        let single_mesh_invalidated = agent.state.path_generation != current_generation;
        let tiled_mesh_invalidated =
            current_tiled_generation != 0 && agent.last_tiled_generation != current_tiled_generation;
        if (single_mesh_invalidated || tiled_mesh_invalidated) && !agent.state.path.is_empty() {
            agent.state.path = NavPath3D::empty();
            agent.state.waypoint_index = 0;
        }
        if agent.state.path.is_empty() {
            agent.state.path = nav_world.find_path(transform.position(), destination, agent.agent_type_id);
            agent.state.waypoint_index = 0;
            agent.state.path_generation = current_generation;
            agent.last_tiled_generation = current_tiled_generation;
            if agent.state.path.is_empty() {
                stop_agent(&mut agent.state, entity, rvo);
                continue;
            }
        }

        if agent.state.path.waypoints().is_empty() {
            stop_agent(&mut agent.state, entity, rvo);
            continue;
        }

        let stopping_distance = agent.stopping_distance;
        if advance_agent_waypoints(
            &mut agent.state,
            transform.position(),
            stopping_distance,
            entity,
            rvo,
            horizontal_distance,
        ) {
            continue;
        }

        let nav_mesh_links = nav_world
            .query(agent.agent_type_id)
            .map(|q| q.nav_mesh().off_mesh_links())
            .unwrap_or(&[]);

        let agent_pos = transform.position();
        let mut entered_link: Option<(OffMeshLink, Vec3, Vec3)> = None;
        for link in nav_mesh_links.iter().chain(component_links.iter()) {
            let trigger_start = horizontal_distance(agent_pos, link.start) <= OFF_MESH_LINK_TRIGGER_RADIUS;
            let trigger_end =
                link.bidirectional && horizontal_distance(agent_pos, link.end) <= OFF_MESH_LINK_TRIGGER_RADIUS;
            if trigger_start {
                entered_link = Some((link.clone(), link.start.to_glam(), link.end.to_glam()));
                break;
            }
            if trigger_end {
                entered_link = Some((link.clone(), link.end.to_glam(), link.start.to_glam()));
                break;
            }
        }
        if let Some((link, start, end)) = entered_link {
            agent.on_off_mesh_link = true;
            let tag = link.tag.clone();
            let bidirectional = link.bidirectional;
            let traversed = OffMeshLink {
                start: start.to_script(),
                end: end.to_script(),
                bidirectional: link.bidirectional,
                area: link.area,
                width: link.width,
                tag: link.tag.clone(),
            };
            agent.current_off_mesh_link = Some(traversed);
            stop_agent(&mut agent.state, entity, rvo);
            events.send(OffMeshLinkTraversal {
                entity,
                link_start: start,
                link_end: end,
                tag,
                bidirectional,
            });
            continue;
        }

        let waypoints = agent.state.path.waypoints();
        let last_index = waypoints.len() - 1;
        let idx = agent.state.waypoint_index.min(last_index);
        let waypoint = waypoints[idx];
        let dist_xz = horizontal_distance(agent_pos, waypoint);
        let preferred_speed = auto_braking_speed(
            agent.speed,
            dist_xz,
            agent.stopping_distance,
            agent.auto_braking,
            idx == last_index,
        );
        let direction = if dist_xz > 1e-5 {
            Vec3::new(waypoint.x - agent_pos.x, 0.0, waypoint.z - agent_pos.z) / dist_xz
        } else {
            Vec3::ZERO
        };
        let acceleration = agent.acceleration;
        steer_agent_velocity(
            &mut agent.state,
            (direction * preferred_speed).to_script(),
            acceleration,
            dt,
        );

        if agent.avoidance_enabled {
            let preferred = agent.state.preferred_velocity;
            rvo.set_preferred_velocity(entity, Vec2::new(preferred.x, preferred.z));
        }
    }

    registry.release_undriven(rvo);
}

/// Distance between two points projected onto the XZ plane.
fn horizontal_distance(a: Vector3, b: Vector3) -> f32 {
    let dx = b.x - a.x;
    let dz = b.z - a.z;
    (dx * dx + dz * dz).sqrt()
}

#[cfg(test)]
#[path = "../tests/systems/agent/mod.rs"]
mod tests;
