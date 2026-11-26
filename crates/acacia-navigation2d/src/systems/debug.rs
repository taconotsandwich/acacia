//! 2D navmesh, agent and obstacle overlays, drawn in the XY plane at `z = 0`.

use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, GlobalTransform2D};
use acacia_navigation::debug::{
    DebugLine, DebugPoint, DebugTri, NavDebugConfig, NavDebugDrawBuffer, NavDebugFlags,
};
use glam::{Vec2, Vec3};

use crate::world::{Avoidance2D, NavigationWorld2D};
use crate::{NavMeshAgent2D, NavMeshObstacle2D, NavMeshPolygon2D, ObstacleShape2D};

const DEFAULT_OBSTACLE_AGENT_RADIUS: f32 = 0.5;
const COLOR_EDGE: [f32; 4] = [1.0, 1.0, 1.0, 0.8];
const COLOR_AGENT_PATH: [f32; 4] = [0.0, 1.0, 1.0, 0.9];
const COLOR_AGENT_VELOCITY: [f32; 4] = [0.2, 0.9, 0.2, 1.0];
const COLOR_AGENT_PREFERRED: [f32; 4] = [0.2, 0.4, 1.0, 1.0];
const COLOR_AGENT_RADIUS: [f32; 4] = [0.8, 0.8, 1.0, 0.6];
const COLOR_NEXT_WAYPOINT: [f32; 4] = [1.0, 0.2, 1.0, 1.0];
const COLOR_OBSTACLE_CARVE: [f32; 4] = [1.0, 0.2, 0.2, 0.4];
const AGENT_RADIUS_SEGMENTS: usize = 16;
const OBSTACLE_RING_SEGMENTS: usize = 16;

type AgentDebugQuery2D<'w> =
    Query<'w, (Entity, &'static NavMeshAgent2D, &'static GlobalTransform2D), Active>;
type ObstacleDebugQuery2D<'w> = Query<
    'w,
    (
        Entity,
        &'static NavMeshObstacle2D,
        &'static GlobalTransform2D,
    ),
    Active,
>;

/// Draw every loaded 2D navmesh: polygon fills, edges and wireframe.
pub fn nav_debug_draw_navmesh_2d(
    config: Res<NavDebugConfig>,
    mut buffer: ResMut<NavDebugDrawBuffer>,
    nav_world: Res<NavigationWorld2D>,
) {
    if !config.enabled {
        return;
    }

    let flags = config.flags;
    let fill = flags.contains(NavDebugFlags::WALKABLE_POLYGONS);
    let edges = flags.intersects(NavDebugFlags::POLYGON_EDGES | NavDebugFlags::NAVMESH_WIREFRAME);
    if !fill && !edges {
        return;
    }

    for agent_type_id in nav_world.loaded_agent_types() {
        let Some(query) = nav_world.get_query(agent_type_id) else {
            continue;
        };
        let mesh = query.navmesh();
        for polygon in mesh.polygons() {
            let outline = polygon_outline(polygon, mesh.vertices());
            if outline.len() < 3 {
                continue;
            }
            if fill {
                let color = polygon_fill_color(&config, polygon.area, flags);
                fan_triangulate(&outline, color, &mut buffer.triangles);
            }
            if edges {
                push_loop(&outline, COLOR_EDGE, &mut buffer.lines);
            }
        }
    }
}

/// Draw 2D agent paths, velocities, waypoints and radii, and the outlines
/// carving obstacles cut.
pub fn nav_debug_draw_2d(
    config: Res<NavDebugConfig>,
    mut buffer: ResMut<NavDebugDrawBuffer>,
    avoidance: Res<Avoidance2D>,
    agents: AgentDebugQuery2D<'_>,
    obstacles: ObstacleDebugQuery2D<'_>,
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
                if let Some(first) = waypoints.first() {
                    push_line(position, *first, COLOR_AGENT_PATH, &mut buffer.lines);
                    for window in waypoints.windows(2) {
                        push_line(window[0], window[1], COLOR_AGENT_PATH, &mut buffer.lines);
                    }
                }
            }

            if flags
                .intersects(NavDebugFlags::AGENT_VELOCITIES | NavDebugFlags::PREFERRED_VS_ACTUAL)
            {
                push_vector(
                    position,
                    agent.velocity(),
                    COLOR_AGENT_VELOCITY,
                    &mut buffer.lines,
                );
            }

            if flags.contains(NavDebugFlags::PREFERRED_VS_ACTUAL) {
                let preferred = avoidance
                    .simulation
                    .get_preferred_velocity(entity)
                    .unwrap_or_else(|| agent.desired_velocity());
                push_vector(
                    position,
                    preferred,
                    COLOR_AGENT_PREFERRED,
                    &mut buffer.lines,
                );
            }

            if flags.contains(NavDebugFlags::NEXT_WAYPOINT)
                && let Some(next) = next_waypoint(agent, position)
            {
                buffer.points.push(DebugPoint {
                    p: xy(next),
                    radius: 0.2,
                    color: COLOR_NEXT_WAYPOINT,
                });
            }

            if flags.contains(NavDebugFlags::AGENT_RADII) {
                push_circle(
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

fn xy(point: Vec2) -> Vec3 {
    point.extend(0.0)
}

fn polygon_outline(polygon: &NavMeshPolygon2D, vertices: &[Vec2]) -> Vec<Vec3> {
    polygon
        .vertex_indices
        .iter()
        .filter_map(|index| vertices.get(*index as usize))
        .map(|vertex| xy(*vertex))
        .collect()
}

fn polygon_fill_color(config: &NavDebugConfig, area: u8, flags: NavDebugFlags) -> [f32; 4] {
    let index = if flags.contains(NavDebugFlags::AREA_COLORS) {
        area as usize
    } else {
        0
    };
    let mut color = config.area_colors[index.min(63)];
    color[3] = (color[3] * config.overlay_alpha).clamp(0.0, 1.0);
    color
}

fn fan_triangulate(vertices: &[Vec3], color: [f32; 4], output: &mut Vec<DebugTri>) {
    let Some((anchor, rest)) = vertices.split_first() else {
        return;
    };
    for window in rest.windows(2) {
        output.push(DebugTri {
            a: *anchor,
            b: window[0],
            c: window[1],
            color,
        });
    }
}

fn push_loop(points: &[Vec3], color: [f32; 4], output: &mut Vec<DebugLine>) {
    for (index, start) in points.iter().enumerate() {
        output.push(DebugLine {
            a: *start,
            b: points[(index + 1) % points.len()],
            color,
        });
    }
}

fn push_line(start: Vec2, end: Vec2, color: [f32; 4], output: &mut Vec<DebugLine>) {
    output.push(DebugLine {
        a: xy(start),
        b: xy(end),
        color,
    });
}

fn push_vector(origin: Vec2, vector: Vec2, color: [f32; 4], output: &mut Vec<DebugLine>) {
    if vector.length_squared() > 1e-6 {
        push_line(origin, origin + vector * 0.5, color, output);
    }
}

fn push_circle(
    center: Vec2,
    radius: f32,
    segments: usize,
    color: [f32; 4],
    output: &mut Vec<DebugLine>,
) {
    if segments < 3 || radius <= 0.0 {
        return;
    }
    let step = std::f32::consts::TAU / segments as f32;
    let ring: Vec<Vec3> = (0..segments)
        .map(|index| xy(center + Vec2::from_angle(index as f32 * step) * radius))
        .collect();
    push_loop(&ring, color, output);
}

fn push_obstacle_carve(
    center: Vec2,
    shape: &ObstacleShape2D,
    agent_radius: f32,
    output: &mut Vec<DebugLine>,
) {
    match *shape {
        ObstacleShape2D::Box { half_extents } => {
            let half = half_extents.max(Vec2::ZERO) + Vec2::splat(agent_radius);
            let corners = [
                xy(center + Vec2::new(half.x, half.y)),
                xy(center + Vec2::new(-half.x, half.y)),
                xy(center + Vec2::new(-half.x, -half.y)),
                xy(center + Vec2::new(half.x, -half.y)),
            ];
            push_loop(&corners, COLOR_OBSTACLE_CARVE, output);
        }
        ObstacleShape2D::Circle { radius } => push_circle(
            center,
            radius.max(0.0) + agent_radius,
            OBSTACLE_RING_SEGMENTS,
            COLOR_OBSTACLE_CARVE,
            output,
        ),
    }
}

fn next_waypoint(agent: &NavMeshAgent2D, position: Vec2) -> Option<Vec2> {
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
