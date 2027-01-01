//! 3D agent and obstacle overlays appended to the shared navmesh debug draw.

use acacia_core::engine::ToGlam;
use acacia_core::{Entity, Vector3};
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, WorldTransform3D};
use acacia_navigation::debug::{
    COLOR_OBSTACLE_CARVE, DEFAULT_OBSTACLE_AGENT_RADIUS, DebugLine, NavDebugConfig, NavDebugDrawBuffer, NavDebugFlags,
    NavDebugPlane, OBSTACLE_RING_SEGMENTS, push_agent_debug, push_box_outline_in_plane, push_circle_in_plane,
};
use glam::Vec3;

use crate::components::{NavMeshAgent3D, NavMeshObstacle3D};
use crate::obstacle::ObstacleShape3D;
use crate::resources::Avoidance3D;

type AgentDebugQuery<'w> = Query<'w, (Entity, &'static NavMeshAgent3D, &'static WorldTransform3D), Active>;
type ObstacleDebugQuery<'w> = Query<'w, (Entity, &'static NavMeshObstacle3D, &'static WorldTransform3D), Active>;

/// Append 3D agent and obstacle primitives after the shared world overlay.
pub fn nav_debug_draw_3d(
    config: Res<NavDebugConfig>,
    mut buffer: ResMut<NavDebugDrawBuffer>,
    avoidance: Res<Avoidance3D>,
    agents: AgentDebugQuery<'_>,
    obstacles: ObstacleDebugQuery<'_>,
) {
    if !config.enabled {
        return;
    }

    let flags = config.flags;
    if flags.intersects(
        NavDebugFlags::AGENT_PATHS
            | NavDebugFlags::AGENT_VELOCITIES
            | NavDebugFlags::AGENT_RADII
            | NavDebugFlags::PREFERRED_VS_ACTUAL
            | NavDebugFlags::NEXT_WAYPOINT,
    ) {
        for (entity, agent, transform) in agents.iter() {
            let preferred = match avoidance.simulation.preferred_velocity(entity) {
                Some(velocity) => Vector3::new(velocity.x, 0.0, velocity.y),
                None => agent.desired_velocity(),
            };
            push_agent_debug(
                NavDebugPlane::Xz,
                flags,
                transform.position(),
                &agent.state,
                agent.radius,
                preferred,
                &mut buffer,
            );
        }
    }

    if flags.contains(NavDebugFlags::OBSTACLE_CARVE) {
        for (_, obstacle, transform) in obstacles.iter() {
            if obstacle.carve {
                push_obstacle_carve(
                    transform.position().to_glam(),
                    &obstacle.shape,
                    DEFAULT_OBSTACLE_AGENT_RADIUS,
                    &mut buffer.lines,
                );
            }
        }
    }
}

fn push_circle_xz(center: Vec3, radius: f32, segments: usize, color: [f32; 4], output: &mut Vec<DebugLine>) {
    push_circle_in_plane(NavDebugPlane::Xz, center, radius, segments, color, output);
}

fn push_obstacle_carve(center: Vec3, shape: &ObstacleShape3D, agent_radius: f32, output: &mut Vec<DebugLine>) {
    match *shape {
        ObstacleShape3D::Box { half_extents } => {
            let half_x = half_extents.x.max(0.0) + agent_radius;
            let half_z = half_extents.z.max(0.0) + agent_radius;
            push_box_outline_in_plane(NavDebugPlane::Xz, center, half_x, half_z, COLOR_OBSTACLE_CARVE, output);
        }
        ObstacleShape3D::Cylinder { radius, .. } => push_circle_xz(
            center,
            radius.max(0.0) + agent_radius,
            OBSTACLE_RING_SEGMENTS,
            COLOR_OBSTACLE_CARVE,
            output,
        ),
    }
}

#[cfg(test)]
use acacia_navigation::debug::next_waypoint_point;

#[cfg(test)]
fn next_waypoint(agent: &NavMeshAgent3D, position: Vector3) -> Option<Vector3> {
    next_waypoint_point(&agent.state, position)
}

#[cfg(test)]
#[path = "../tests/systems/debug/mod.rs"]
mod tests;
