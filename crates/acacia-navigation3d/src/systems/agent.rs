//! Agent steering system. Implements path resolution, waypoint advancement,
//! off-mesh-link detection, and preferred-velocity computation. Per spec §5
//! the system runs in `Phase::FixedUpdate` in set `"NavAgentUpdate"`, between
//! `"NavObstacleCarve"` and `"NavRvoStep"`.

use acacia_app::Time;
use acacia_core::Entity;
use acacia_ecs::system::param::{EventWriter, Query, Res, ResMut};
use acacia_ecs::{Active, FixedTimestep, GlobalTransform3D};
use acacia_navigation::rvo::{RvoAgentParams, RvoAgentRegistry, RvoSimulation};
use acacia_navigation_core::events::OffMeshLinkTraversal;
use acacia_navigation_core::off_mesh_link::OffMeshLink;
use acacia_navigation_core::path::NavPath3D;
use acacia_navigation_core::resources::{Avoidance3D, NavigationWorld};
use glam::{Vec2, Vec3};

use crate::components::NavMeshAgent3D;

/// Distance below which the agent is considered to have reached a waypoint
/// when the agent's own `stopping_distance` is smaller (final waypoint uses
/// `stopping_distance` directly).
const WAYPOINT_ARRIVE_FALLBACK: f32 = 0.25;

/// Distance threshold for off-mesh-link start detection. The agent enters
/// the link as soon as it is within this radius of the link's start point.
const OFF_MESH_LINK_TRIGGER_RADIUS: f32 = 0.5;

pub type AgentQuery3D<'w> = Query<
    'w,
    (
        Entity,
        &'static mut NavMeshAgent3D,
        &'static GlobalTransform3D,
    ),
    Active,
>;

/// Updates agent paths, steers each agent toward its next waypoint, fires
/// off-mesh-link events when relevant, and publishes a preferred velocity
/// into the RVO simulation. The actual avoidance step and transform
/// integration happen in [`crate::systems::rvo::rvo_system`].
#[allow(clippy::too_many_arguments)]
pub fn nav_mesh_agent_system(
    agents: AgentQuery3D<'_>,
    links: Query<&OffMeshLink, Active>,
    nav_world: Res<NavigationWorld>,
    mut avoidance: ResMut<Avoidance3D>,
    time: Res<Time>,
    fixed_timestep: Option<Res<FixedTimestep>>,
    mut events: EventWriter<OffMeshLinkTraversal>,
) {
    // Prefer the configured fixed delta when the schedule is driving us
    // through `FixedUpdate`; otherwise fall back to the wall-clock Time
    // delta so tests / editor mode still produce reasonable motion.
    let dt = fixed_timestep
        .as_ref()
        .map(|fs| fs.fixed_delta_secs)
        .filter(|d| *d > 0.0)
        .unwrap_or_else(|| time.delta_secs())
        .max(0.0);

    let Avoidance3D {
        simulation,
        registry,
    } = &mut *avoidance;
    update_nav_mesh_agents_3d(
        agents,
        links,
        &nav_world,
        simulation,
        registry,
        dt,
        &mut events,
    );
}

/// Update 3D agents without owning the schedule-level resource parameters.
/// Agents that are no longer active or no longer avoid leave `rvo`.
pub fn update_nav_mesh_agents_3d(
    mut agents: AgentQuery3D<'_>,
    links: Query<&OffMeshLink, Active>,
    nav_world: &NavigationWorld,
    rvo: &mut RvoSimulation,
    registry: &mut RvoAgentRegistry,
    dt: f32,
    events: &mut EventWriter<OffMeshLinkTraversal>,
) {
    // Gather component-authored off-mesh links once. Combined with links
    // baked into the navmesh, this is the set checked per agent for
    // arrival.
    let component_links: Vec<OffMeshLink> = links.iter().cloned().collect();

    for (entity, agent, transform) in agents.iter_mut() {
        // ---------------------------------------------------------------
        // Step 0: ensure RVO knows about this agent.
        // ---------------------------------------------------------------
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

        // Keep RVO position in sync regardless of whether we will set a
        // preferred velocity this tick.
        rvo.set_position(
            entity,
            Vec2::new(transform.position.x, transform.position.z),
        );

        // ---------------------------------------------------------------
        // Step 1: pause when on an off-mesh link. Zero the velocity and
        // wait for the gameplay code to call `complete_off_mesh_link()`.
        // ---------------------------------------------------------------
        if agent.on_off_mesh_link {
            agent.velocity = Vec3::ZERO;
            agent.preferred_velocity = Vec3::ZERO;
            rvo.set_preferred_velocity(entity, Vec2::ZERO);
            continue;
        }

        // ---------------------------------------------------------------
        // Step 2: resolve the path if we have a destination and no cached
        // waypoints. find_path projects start/goal to the nearest navmesh
        // points internally.
        // ---------------------------------------------------------------
        let destination = match agent.destination {
            Some(d) => d,
            None => {
                agent.velocity = Vec3::ZERO;
                agent.preferred_velocity = Vec3::ZERO;
                rvo.set_preferred_velocity(entity, Vec2::ZERO);
                continue;
            }
        };
        // Step 1.5: invalidate the cached path when either the single-mesh
        // navmesh generation OR the tiled-navmesh generation has advanced
        // since we computed it. Re-planning is forced by clearing the cached
        // waypoints. The tiled check is a no-op when no tiled navmesh is
        // registered for this agent type.
        let current_generation = nav_world.navmesh_generation(agent.agent_type_id);
        let current_tiled_generation = nav_world
            .tiled_navmesh(agent.agent_type_id)
            .map(|tiled| tiled.generation())
            .unwrap_or(0);
        let single_mesh_invalidated = agent.path_generation != current_generation;
        let tiled_mesh_invalidated = current_tiled_generation != 0
            && agent.last_tiled_generation != current_tiled_generation;
        if (single_mesh_invalidated || tiled_mesh_invalidated) && !agent.path.is_empty() {
            agent.path = NavPath3D::empty();
            agent.waypoint_index = 0;
        }
        if agent.path.is_empty() {
            let new_path =
                nav_world.find_path(transform.position, destination, agent.agent_type_id);
            agent.path = new_path;
            agent.waypoint_index = 0;
            agent.path_generation = current_generation;
            agent.last_tiled_generation = current_tiled_generation;
            if agent.path.is_empty() {
                // No path: stop and report no progress.
                agent.velocity = Vec3::ZERO;
                agent.preferred_velocity = Vec3::ZERO;
                rvo.set_preferred_velocity(entity, Vec2::ZERO);
                continue;
            }
        }

        // ---------------------------------------------------------------
        // Step 3: walk the path. Use the XZ distance to the next waypoint
        // for arrival checks (Y is dominated by navmesh detail height and
        // is not meaningful for "did I get there yet").
        // ---------------------------------------------------------------
        let waypoints = agent.path.waypoints();
        if waypoints.is_empty() {
            agent.velocity = Vec3::ZERO;
            agent.preferred_velocity = Vec3::ZERO;
            rvo.set_preferred_velocity(entity, Vec2::ZERO);
            continue;
        }

        // Per-waypoint advance threshold: tighter than the stopping
        // distance so the agent does not orbit around intermediate corners.
        let waypoint_threshold = agent.stopping_distance.max(WAYPOINT_ARRIVE_FALLBACK);
        let last_index = waypoints.len() - 1;

        loop {
            let idx = agent.waypoint_index.min(last_index);
            let waypoint = waypoints[idx];
            let dist_xz = horizontal_distance(transform.position, waypoint);
            if idx == last_index {
                if dist_xz <= agent.stopping_distance {
                    agent.has_reached = true;
                    agent.velocity = Vec3::ZERO;
                    agent.preferred_velocity = Vec3::ZERO;
                    agent.destination = None;
                    rvo.set_preferred_velocity(entity, Vec2::ZERO);
                }
                break;
            } else if dist_xz <= waypoint_threshold {
                agent.waypoint_index += 1;
                continue;
            } else {
                break;
            }
        }

        if agent.has_reached {
            continue;
        }

        // ---------------------------------------------------------------
        // Step 4: check for off-mesh-link entry. A link is triggered when
        // the agent is within OFF_MESH_LINK_TRIGGER_RADIUS of a link's
        // start (or end, for bidirectional links). We check both
        // navmesh-baked links and ECS-component links.
        // ---------------------------------------------------------------
        let navmesh_links = nav_world
            .get_query(agent.agent_type_id)
            .map(|q| q.navmesh().off_mesh_links())
            .unwrap_or(&[]);

        let agent_pos = transform.position;
        let mut entered_link: Option<(OffMeshLink, Vec3, Vec3)> = None;
        for link in navmesh_links.iter().chain(component_links.iter()) {
            let trigger_start =
                horizontal_distance(agent_pos, link.start) <= OFF_MESH_LINK_TRIGGER_RADIUS;
            let trigger_end = link.bidirectional
                && horizontal_distance(agent_pos, link.end) <= OFF_MESH_LINK_TRIGGER_RADIUS;
            if trigger_start {
                entered_link = Some((link.clone(), link.start, link.end));
                break;
            }
            if trigger_end {
                entered_link = Some((link.clone(), link.end, link.start));
                break;
            }
        }
        if let Some((link, start, end)) = entered_link {
            agent.on_off_mesh_link = true;
            agent.velocity = Vec3::ZERO;
            agent.preferred_velocity = Vec3::ZERO;
            // Reorient the stored link so its `start` field matches the
            // direction this agent is traveling; gameplay code reading
            // `current_off_mesh_link()` consistently sees `start` = where
            // the agent currently is.
            let tag = link.tag.clone();
            let bidirectional = link.bidirectional;
            let traversed = OffMeshLink {
                start,
                end,
                bidirectional: link.bidirectional,
                area: link.area,
                width: link.width,
                tag: link.tag.clone(),
            };
            agent.current_off_mesh_link = Some(traversed);
            rvo.set_preferred_velocity(entity, Vec2::ZERO);
            events.send(OffMeshLinkTraversal {
                entity,
                link_start: start,
                link_end: end,
                tag,
                bidirectional,
            });
            continue;
        }

        // ---------------------------------------------------------------
        // Step 5: compute preferred velocity toward the current waypoint.
        // Use XZ direction; Y of the velocity is interpolated from the
        // waypoint heights so vertical alignment matches the navmesh.
        // ---------------------------------------------------------------
        let idx = agent.waypoint_index.min(last_index);
        let waypoint = waypoints[idx];
        let dist_xz = horizontal_distance(agent_pos, waypoint);

        let mut preferred_speed = agent.speed;
        if agent.auto_braking && idx == last_index {
            let braking = (dist_xz / agent.stopping_distance.max(1e-3)).clamp(0.0, 1.0);
            preferred_speed *= braking;
        }
        preferred_speed = preferred_speed.max(0.0);

        let direction = if dist_xz > 1e-5 {
            Vec3::new(waypoint.x - agent_pos.x, 0.0, waypoint.z - agent_pos.z) / dist_xz
        } else {
            Vec3::ZERO
        };
        // Smooth velocity changes with the configured acceleration so the
        // agent does not snap to full speed on the first frame. The previous
        // post-RVO `agent.velocity` is the smoothing baseline so RVO-induced
        // detours are propagated forward.
        let target_velocity = direction * preferred_speed;
        let max_delta = (agent.acceleration * dt).max(0.0);
        let delta = target_velocity - agent.velocity;
        let smoothed = if max_delta > 0.0 && delta.length() > max_delta {
            agent.velocity + delta.normalize() * max_delta
        } else {
            target_velocity
        };
        // Pre-RVO preferred velocity is the steering output. The post-RVO
        // velocity in `agent.velocity` is computed by `rvo_system`.
        agent.preferred_velocity = smoothed;
        // Agents that opted out of RVO never get a post-RVO override, so the
        // agent system writes the steering velocity straight into
        // `agent.velocity` here. Avoidance-enabled agents will have this
        // value overwritten by `rvo_system` later in the same tick.
        agent.velocity = smoothed;

        // ---------------------------------------------------------------
        // Step 6: publish the preferred (XZ) velocity into RVO. Agents
        // with avoidance disabled keep `agent.velocity` directly; the RVO
        // step still runs but does not affect them (their RVO entry is
        // never added in Step 0).
        // ---------------------------------------------------------------
        if agent.avoidance_enabled {
            rvo.set_preferred_velocity(entity, Vec2::new(smoothed.x, smoothed.z));
        }
    }

    // Agents this system stopped driving leave the shared simulation before
    // the RVO step, so the remaining agents no longer avoid them.
    registry.release_undriven(rvo);

    // Transforms are read-only here; mutable transform integration is
    // intentionally deferred to `rvo_system` so it sees the avoidance-
    // adjusted velocities.
}

/// Distance between two points projected onto the XZ plane.
fn horizontal_distance(a: Vec3, b: Vec3) -> f32 {
    let dx = b.x - a.x;
    let dz = b.z - a.z;
    (dx * dx + dz * dz).sqrt()
}

#[cfg(test)]
#[path = "../tests/systems/agent/mod.rs"]
mod tests;
