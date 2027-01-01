//! 2D navmesh, agent and obstacle overlays, drawn in the XY plane at `z = 0`.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Entity, Vector2};
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, WorldTransform2D};
use acacia_navigation::debug::{
    COLOR_EDGE, COLOR_OBSTACLE_CARVE, DEFAULT_OBSTACLE_AGENT_RADIUS, DebugLine, NavDebugConfig, NavDebugDrawBuffer,
    NavDebugFlags, NavDebugPlane, OBSTACLE_RING_SEGMENTS, fan_triangulate, polygon_fill_color, push_agent_debug,
    push_box_outline_in_plane, push_circle_in_plane, push_loop_lines,
};
use glam::{Vec2, Vec3};

use crate::world::{Avoidance2D, NavigationWorld2D};
use crate::{NavMeshAgent2D, NavMeshObstacle2D, NavMeshPolygon2D, ObstacleShape2D};

type AgentDebugQuery2D<'w> = Query<'w, (Entity, &'static NavMeshAgent2D, &'static WorldTransform2D), Active>;
type ObstacleDebugQuery2D<'w> = Query<'w, (Entity, &'static NavMeshObstacle2D, &'static WorldTransform2D), Active>;

/// Draw every loaded 2D navmesh: polygon fills, edges and wireframe.
pub fn nav_debug_draw_nav_mesh_2d(
    config: Res<NavDebugConfig>,
    mut buffer: ResMut<NavDebugDrawBuffer>,
    nav_world: Res<NavigationWorld2D>,
) {
    if !config.enabled {
        return;
    }

    let flags = config.flags;
    let fill = flags.contains(NavDebugFlags::WALKABLE_POLYGONS);
    let edges = flags.intersects(NavDebugFlags::POLYGON_EDGES | NavDebugFlags::NAV_MESH_WIREFRAME);
    if !fill && !edges {
        return;
    }

    for agent_type_id in nav_world.loaded_agent_types() {
        let Some(query) = nav_world.query(agent_type_id) else {
            continue;
        };
        let mesh = query.nav_mesh();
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
                push_loop_lines(&outline, COLOR_EDGE, &mut buffer.lines);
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
            let preferred = avoidance
                .simulation
                .preferred_velocity(entity)
                .map_or_else(|| agent.desired_velocity(), ToScript::to_script);
            push_agent_debug(
                NavDebugPlane::Xy,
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

fn polygon_outline(polygon: &NavMeshPolygon2D, vertices: &[Vec2]) -> Vec<Vec3> {
    polygon
        .vertex_indices
        .iter()
        .filter_map(|index| vertices.get(*index as usize))
        .map(|vertex| vertex.extend(0.0))
        .collect()
}

fn push_obstacle_carve(center: Vec2, shape: &ObstacleShape2D, agent_radius: f32, output: &mut Vec<DebugLine>) {
    let origin = center.extend(0.0);
    match *shape {
        ObstacleShape2D::Box { half_extents } => {
            let half = half_extents.max(Vector2::ZERO).to_glam() + Vec2::splat(agent_radius);
            push_box_outline_in_plane(NavDebugPlane::Xy, origin, half.x, half.y, COLOR_OBSTACLE_CARVE, output);
        }
        ObstacleShape2D::Circle { radius } => push_circle_in_plane(
            NavDebugPlane::Xy,
            origin,
            radius.max(0.0) + agent_radius,
            OBSTACLE_RING_SEGMENTS,
            COLOR_OBSTACLE_CARVE,
            output,
        ),
    }
}
