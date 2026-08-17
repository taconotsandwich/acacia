//! 3D agent and obstacle overlays appended to the shared navmesh debug draw.

use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, GlobalTransform3D};
use glam::Vec3;

use crate::components::{NavMeshAgent3D, NavMeshObstacle3D};
use crate::debug::{DebugLine, DebugPoint, NavDebugConfig, NavDebugDrawBuffer, NavDebugFlags};
use crate::obstacle::ObstacleShape3D;
use crate::rvo::RvoSimulation;

const DEFAULT_OBSTACLE_AGENT_RADIUS: f32 = 0.5;
const COLOR_AGENT_PATH: [f32; 4] = [0.0, 1.0, 1.0, 0.9];
const COLOR_AGENT_VELOCITY: [f32; 4] = [0.2, 0.9, 0.2, 1.0];
const COLOR_AGENT_PREFERRED: [f32; 4] = [0.2, 0.4, 1.0, 1.0];
const COLOR_AGENT_RADIUS: [f32; 4] = [0.8, 0.8, 1.0, 0.6];
const COLOR_NEXT_WAYPOINT: [f32; 4] = [1.0, 0.2, 1.0, 1.0];
const COLOR_OBSTACLE_CARVE: [f32; 4] = [1.0, 0.2, 0.2, 0.4];
const AGENT_RADIUS_SEGMENTS: usize = 16;
const OBSTACLE_RING_SEGMENTS: usize = 16;

type AgentDebugQuery<'w> =
    Query<'w, (Entity, &'static NavMeshAgent3D, &'static GlobalTransform3D), Active>;
type ObstacleDebugQuery<'w> = Query<
    'w,
    (
        Entity,
        &'static NavMeshObstacle3D,
        &'static GlobalTransform3D,
    ),
    Active,
>;

/// Append 3D agent and obstacle primitives after the shared world overlay.
pub fn nav_debug_draw_3d(
    config: Res<NavDebugConfig>,
    mut buffer: ResMut<NavDebugDrawBuffer>,
    rvo: Res<RvoSimulation>,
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
            let position = transform.position;

            if flags.contains(NavDebugFlags::AGENT_PATHS) {
                let waypoints = agent.path().waypoints();
                if !waypoints.is_empty() {
                    buffer.lines.push(DebugLine {
                        a: position,
                        b: waypoints[0],
                        color: COLOR_AGENT_PATH,
                    });
                    for window in waypoints.windows(2) {
                        buffer.lines.push(DebugLine {
                            a: window[0],
                            b: window[1],
                            color: COLOR_AGENT_PATH,
                        });
                    }
                }
            }

            if flags.contains(NavDebugFlags::AGENT_VELOCITIES) {
                let velocity = agent.velocity();
                if velocity.length_squared() > 1e-6 {
                    buffer.lines.push(DebugLine {
                        a: position,
                        b: position + velocity * 0.5,
                        color: COLOR_AGENT_VELOCITY,
                    });
                }
            }

            if flags.contains(NavDebugFlags::PREFERRED_VS_ACTUAL) {
                let velocity = agent.velocity();
                if velocity.length_squared() > 1e-6 {
                    buffer.lines.push(DebugLine {
                        a: position,
                        b: position + velocity * 0.5,
                        color: COLOR_AGENT_VELOCITY,
                    });
                }
                let preferred = match rvo.get_preferred_velocity(entity) {
                    Some(velocity) => Vec3::new(velocity.x, 0.0, velocity.y),
                    None => agent.desired_velocity(),
                };
                if preferred.length_squared() > 1e-6 {
                    buffer.lines.push(DebugLine {
                        a: position,
                        b: position + preferred * 0.5,
                        color: COLOR_AGENT_PREFERRED,
                    });
                }
            }

            if flags.contains(NavDebugFlags::NEXT_WAYPOINT) {
                if let Some(next) = next_waypoint(agent, position) {
                    buffer.points.push(DebugPoint {
                        p: next,
                        radius: 0.2,
                        color: COLOR_NEXT_WAYPOINT,
                    });
                }
            }

            if flags.contains(NavDebugFlags::AGENT_RADII) {
                push_circle_xz(
                    position,
                    agent.radius.max(0.0),
                    AGENT_RADIUS_SEGMENTS,
                    COLOR_AGENT_RADIUS,
                    &mut buffer.lines,
                );
            }
        }
    }

    if flags.contains(NavDebugFlags::OBSTACLE_CARVE) {
        for (_, obstacle, transform) in obstacles.iter() {
            if obstacle.carve {
                push_obstacle_carve(
                    transform.position,
                    &obstacle.shape,
                    DEFAULT_OBSTACLE_AGENT_RADIUS,
                    &mut buffer.lines,
                );
            }
        }
    }
}

fn push_circle_xz(
    center: Vec3,
    radius: f32,
    segments: usize,
    color: [f32; 4],
    output: &mut Vec<DebugLine>,
) {
    if segments < 3 || radius <= 0.0 {
        return;
    }
    let step = std::f32::consts::TAU / segments as f32;
    for index in 0..segments {
        let start_angle = index as f32 * step;
        let end_angle = (index + 1) as f32 * step;
        output.push(DebugLine {
            a: center + Vec3::new(start_angle.cos() * radius, 0.0, start_angle.sin() * radius),
            b: center + Vec3::new(end_angle.cos() * radius, 0.0, end_angle.sin() * radius),
            color,
        });
    }
}

fn push_obstacle_carve(
    center: Vec3,
    shape: &ObstacleShape3D,
    agent_radius: f32,
    output: &mut Vec<DebugLine>,
) {
    match *shape {
        ObstacleShape3D::Box { half_extents } => {
            let half_x = half_extents.x.max(0.0) + agent_radius;
            let half_z = half_extents.z.max(0.0) + agent_radius;
            let corners = [
                Vec3::new(center.x + half_x, center.y, center.z + half_z),
                Vec3::new(center.x - half_x, center.y, center.z + half_z),
                Vec3::new(center.x - half_x, center.y, center.z - half_z),
                Vec3::new(center.x + half_x, center.y, center.z - half_z),
            ];
            for index in 0..4 {
                output.push(DebugLine {
                    a: corners[index],
                    b: corners[(index + 1) % 4],
                    color: COLOR_OBSTACLE_CARVE,
                });
            }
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

fn next_waypoint(agent: &NavMeshAgent3D, position: Vec3) -> Option<Vec3> {
    let waypoints = agent.path().waypoints();
    if waypoints.is_empty() {
        return agent.destination();
    }
    waypoints
        .iter()
        .copied()
        .find(|waypoint| waypoint.distance_squared(position) > 0.04)
        .or_else(|| waypoints.last().copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_circle_xz_has_one_line_per_segment() {
        let mut output = Vec::new();
        push_circle_xz(Vec3::ZERO, 1.0, 12, [1.0; 4], &mut output);
        assert_eq!(output.len(), 12);
    }

    #[test]
    fn push_circle_xz_zero_segments_emits_nothing() {
        let mut output = Vec::new();
        push_circle_xz(Vec3::ZERO, 1.0, 0, [1.0; 4], &mut output);
        assert!(output.is_empty());
    }

    #[test]
    fn next_waypoint_returns_destination_when_path_empty() {
        let mut agent = NavMeshAgent3D::default();
        agent.set_destination(Vec3::new(5.0, 0.0, 0.0));
        assert_eq!(
            next_waypoint(&agent, Vec3::ZERO),
            Some(Vec3::new(5.0, 0.0, 0.0))
        );
    }

    #[test]
    fn push_obstacle_carve_box_emits_four_lines() {
        let mut output = Vec::new();
        push_obstacle_carve(
            Vec3::ZERO,
            &ObstacleShape3D::Box {
                half_extents: Vec3::splat(1.0),
            },
            0.5,
            &mut output,
        );
        assert_eq!(output.len(), 4);
    }

    #[test]
    fn push_obstacle_carve_cylinder_emits_ring_segments() {
        let mut output = Vec::new();
        push_obstacle_carve(
            Vec3::ZERO,
            &ObstacleShape3D::Cylinder {
                radius: 1.0,
                height: 2.0,
            },
            0.5,
            &mut output,
        );
        assert_eq!(output.len(), OBSTACLE_RING_SEGMENTS);
    }
}
