//! Navigation debug-draw system. Populates [`NavDebugDrawBuffer`] each
//! tick with the primitives requested by [`NavDebugConfig::flags`]. The
//! editor renderer consumes the buffer to draw the navmesh overlay,
//! agent paths, off-mesh-link arcs, and obstacle footprints.
//!
//! Runs in `Phase::PreRender` in set `"NavDebugDraw"`, mirroring the
//! placement of `acacia_physics::systems::debug::physics_debug_draw`.

use acacia_core::Entity;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::GlobalTransform3D;
use glam::Vec3;

use crate::components::{NavMeshAgent, NavMeshObstacle};
use crate::debug::{
    DebugArc, DebugLine, DebugPoint, DebugTri, NavDebugConfig, NavDebugDrawBuffer, NavDebugFlags,
};
use crate::obstacle::ObstacleShape;
use crate::resources::NavigationWorld;

/// Default agent radius assumed when drawing the [`NavDebugFlags::AGENT_RADII`]
/// circle. The navmesh agent type controls the *bake-time* radius; the
/// runtime agent component does not yet expose one, so the overlay uses a
/// conservative humanoid default.
const DEFAULT_AGENT_RADIUS: f32 = 0.5;

/// Color constants. Kept here rather than in the config so they stay in
/// lock-step with the documented spec colors. Per-area fill colors *are*
/// configurable via [`NavDebugConfig::area_colors`].
const COLOR_EDGE: [f32; 4] = [1.0, 1.0, 1.0, 0.8];
const COLOR_LINK: [f32; 4] = [1.0, 0.6, 0.2, 0.9];
const COLOR_AGENT_PATH: [f32; 4] = [0.0, 1.0, 1.0, 0.9];
const COLOR_AGENT_VELOCITY: [f32; 4] = [0.2, 0.9, 0.2, 1.0];
const COLOR_AGENT_PREFERRED: [f32; 4] = [0.2, 0.4, 1.0, 1.0];
const COLOR_AGENT_RADIUS: [f32; 4] = [0.8, 0.8, 1.0, 0.6];
const COLOR_NEXT_WAYPOINT: [f32; 4] = [1.0, 0.2, 1.0, 1.0];
const COLOR_OBSTACLE_CARVE: [f32; 4] = [1.0, 0.2, 0.2, 0.4];

/// Number of segments used when approximating an agent-radius circle.
const AGENT_RADIUS_SEGMENTS: usize = 16;

/// Number of segments used when approximating a cylinder-obstacle ring.
const OBSTACLE_RING_SEGMENTS: usize = 16;

type AgentDebugQuery<'w> = Query<'w, (Entity, &'static NavMeshAgent, &'static GlobalTransform3D)>;
type ObstacleDebugQuery<'w> =
    Query<'w, (Entity, &'static NavMeshObstacle, &'static GlobalTransform3D)>;

/// Populate the [`NavDebugDrawBuffer`] from the current navigation state.
///
/// The buffer is cleared at the start of every tick, so consumers see only
/// the current frame's primitives. The system early-outs when the config
/// is disabled, leaving the buffer empty.
pub fn nav_debug_draw(
    config: Res<NavDebugConfig>,
    mut buffer: ResMut<NavDebugDrawBuffer>,
    nav_world: Res<NavigationWorld>,
    agents: AgentDebugQuery<'_>,
    obstacles: ObstacleDebugQuery<'_>,
) {
    buffer.clear();

    if !config.enabled {
        return;
    }

    let flags = config.flags;

    // -----------------------------------------------------------------
    // Per-navmesh primitives: walkable polygons, edges, off-mesh links,
    // navmesh wireframe.
    // -----------------------------------------------------------------
    if flags.intersects(
        NavDebugFlags::WALKABLE_POLYGONS
            | NavDebugFlags::POLYGON_EDGES
            | NavDebugFlags::OFF_MESH_LINKS
            | NavDebugFlags::NAVMESH_WIREFRAME,
    ) {
        for agent_type_id in nav_world.loaded_agent_types() {
            let query = match nav_world.get_query(agent_type_id) {
                Some(q) => q,
                None => continue,
            };
            let mesh = query.navmesh();
            let vertices = mesh.vertices();
            for poly in mesh.polygons() {
                let active = active_polygon_vertices(poly, vertices);
                if active.len() < 3 {
                    continue;
                }

                if flags.contains(NavDebugFlags::WALKABLE_POLYGONS) {
                    let color = polygon_fill_color(&config, poly.area, flags);
                    fan_triangulate(&active, color, &mut buffer.triangles);
                }
                if flags.contains(NavDebugFlags::POLYGON_EDGES)
                    || flags.contains(NavDebugFlags::NAVMESH_WIREFRAME)
                {
                    for window in active
                        .iter()
                        .copied()
                        .chain(std::iter::once(active[0]))
                        .collect::<Vec<_>>()
                        .windows(2)
                    {
                        buffer.lines.push(DebugLine {
                            a: window[0],
                            b: window[1],
                            color: COLOR_EDGE,
                        });
                    }
                }
            }

            if flags.contains(NavDebugFlags::OFF_MESH_LINKS) {
                for link in mesh.off_mesh_links() {
                    buffer.arcs.push(DebugArc {
                        start: link.start,
                        end: link.end,
                        bidirectional: link.bidirectional,
                        color: COLOR_LINK,
                    });
                }
            }
        }
    }

    // -----------------------------------------------------------------
    // Per-agent primitives.
    // -----------------------------------------------------------------
    if flags.intersects(
        NavDebugFlags::AGENT_PATHS
            | NavDebugFlags::AGENT_VELOCITIES
            | NavDebugFlags::AGENT_RADII
            | NavDebugFlags::PREFERRED_VS_ACTUAL
            | NavDebugFlags::NEXT_WAYPOINT,
    ) {
        for (entity, agent, transform) in agents.iter() {
            let pos = transform.position;

            if flags.contains(NavDebugFlags::AGENT_PATHS) {
                let waypoints = agent.path().waypoints();
                if !waypoints.is_empty() {
                    // First segment: agent -> first waypoint.
                    buffer.lines.push(DebugLine {
                        a: pos,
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
                let v = agent.velocity();
                if v.length_squared() > 1e-6 {
                    buffer.lines.push(DebugLine {
                        a: pos,
                        b: pos + v * 0.5,
                        color: COLOR_AGENT_VELOCITY,
                    });
                }
            }

            if flags.contains(NavDebugFlags::PREFERRED_VS_ACTUAL) {
                // Preferred velocity is read from RVO. RVO stores it in
                // its agent record; in the absence of a public accessor
                // for the preferred velocity we fall back to the agent's
                // own forward direction toward the next waypoint. Either
                // way the actual velocity is the green arrow.
                let v = agent.velocity();
                if v.length_squared() > 1e-6 {
                    buffer.lines.push(DebugLine {
                        a: pos,
                        b: pos + v * 0.5,
                        color: COLOR_AGENT_VELOCITY,
                    });
                }
                if let Some(next) = next_waypoint(agent, pos) {
                    let dir = next - pos;
                    if dir.length_squared() > 1e-6 {
                        let pref = dir.normalize() * agent.speed * 0.5;
                        buffer.lines.push(DebugLine {
                            a: pos,
                            b: pos + pref,
                            color: COLOR_AGENT_PREFERRED,
                        });
                    }
                }
            }

            if flags.contains(NavDebugFlags::NEXT_WAYPOINT) {
                if let Some(next) = next_waypoint(agent, pos) {
                    buffer.points.push(DebugPoint {
                        p: next,
                        radius: 0.2,
                        color: COLOR_NEXT_WAYPOINT,
                    });
                }
            }

            if flags.contains(NavDebugFlags::AGENT_RADII) {
                push_circle_xz(
                    pos,
                    DEFAULT_AGENT_RADIUS,
                    AGENT_RADIUS_SEGMENTS,
                    COLOR_AGENT_RADIUS,
                    &mut buffer.lines,
                );
            }

            // Touch `entity` so the binding remains in scope for future use
            // (e.g. RVO preferred velocity lookups by entity).
            let _ = entity;
        }
    }

    // -----------------------------------------------------------------
    // Per-obstacle carved footprints.
    // -----------------------------------------------------------------
    if flags.contains(NavDebugFlags::OBSTACLE_CARVE) {
        for (_entity, obstacle, transform) in obstacles.iter() {
            if !obstacle.carve {
                continue;
            }
            push_obstacle_carve(
                transform.position,
                &obstacle.shape,
                DEFAULT_AGENT_RADIUS,
                &mut buffer.lines,
            );
        }
    }
}

/// Collect the active vertex positions of a polygon, in CCW order.
fn active_polygon_vertices(poly: &crate::navmesh::NavMeshPolygon, vertices: &[Vec3]) -> Vec<Vec3> {
    let mut out = Vec::with_capacity(poly.vertex_count as usize);
    for &idx in poly.vertex_indices.iter().take(poly.vertex_count as usize) {
        if idx == crate::navmesh::NavMeshPolygon::SENTINEL {
            break;
        }
        if let Some(v) = vertices.get(idx as usize) {
            out.push(*v);
        }
    }
    out
}

/// Resolve the fill color for a polygon given the area index and the
/// `AREA_COLORS` flag. When `AREA_COLORS` is unset, polygons use the
/// walkable (index 0) color so the overlay reads as a single sheet.
fn polygon_fill_color(config: &NavDebugConfig, area: u8, flags: NavDebugFlags) -> [f32; 4] {
    let idx = if flags.contains(NavDebugFlags::AREA_COLORS) {
        area as usize
    } else {
        0
    };
    let mut color = config.area_colors[idx.min(63)];
    // Apply the configured overlay alpha so a single global slider scales
    // every fill at once.
    color[3] = (color[3] * config.overlay_alpha).clamp(0.0, 1.0);
    color
}

/// Fan-triangulate a convex polygon and push the triangles into `out`.
fn fan_triangulate(vertices: &[Vec3], color: [f32; 4], out: &mut Vec<DebugTri>) {
    if vertices.len() < 3 {
        return;
    }
    let anchor = vertices[0];
    for window in vertices[1..].windows(2) {
        out.push(DebugTri {
            a: anchor,
            b: window[0],
            c: window[1],
            color,
        });
    }
}

/// Push an XZ-plane circle approximation as line segments.
fn push_circle_xz(
    center: Vec3,
    radius: f32,
    segments: usize,
    color: [f32; 4],
    out: &mut Vec<DebugLine>,
) {
    if segments < 3 || radius <= 0.0 {
        return;
    }
    let step = std::f32::consts::TAU / segments as f32;
    for i in 0..segments {
        let a0 = i as f32 * step;
        let a1 = (i + 1) as f32 * step;
        let p0 = center + Vec3::new(a0.cos() * radius, 0.0, a0.sin() * radius);
        let p1 = center + Vec3::new(a1.cos() * radius, 0.0, a1.sin() * radius);
        out.push(DebugLine {
            a: p0,
            b: p1,
            color,
        });
    }
}

/// Push the outline of an obstacle's carved footprint (expanded by the
/// default agent radius) for the overlay.
fn push_obstacle_carve(
    center: Vec3,
    shape: &ObstacleShape,
    agent_radius: f32,
    out: &mut Vec<DebugLine>,
) {
    match *shape {
        ObstacleShape::Box { half_extents } => {
            let hx = half_extents.x.max(0.0) + agent_radius;
            let hz = half_extents.z.max(0.0) + agent_radius;
            // XZ rectangle, drawn at the obstacle's Y level for clarity.
            let y = center.y;
            let corners = [
                Vec3::new(center.x + hx, y, center.z + hz),
                Vec3::new(center.x - hx, y, center.z + hz),
                Vec3::new(center.x - hx, y, center.z - hz),
                Vec3::new(center.x + hx, y, center.z - hz),
            ];
            for i in 0..4 {
                out.push(DebugLine {
                    a: corners[i],
                    b: corners[(i + 1) % 4],
                    color: COLOR_OBSTACLE_CARVE,
                });
            }
        }
        ObstacleShape::Cylinder { radius, .. } => {
            push_circle_xz(
                center,
                radius.max(0.0) + agent_radius,
                OBSTACLE_RING_SEGMENTS,
                COLOR_OBSTACLE_CARVE,
                out,
            );
        }
    }
}

/// Resolve the agent's next waypoint, or fall back to its destination when
/// the path is empty.
fn next_waypoint(agent: &NavMeshAgent, fallback: Vec3) -> Option<Vec3> {
    let waypoints = agent.path().waypoints();
    if waypoints.is_empty() {
        return agent.destination();
    }
    // The agent system advances `waypoint_index` as the agent reaches
    // each corner. We do not have direct access to that index from the
    // public API; we expose it indirectly by walking the path until the
    // first waypoint we are not already near. The result is good enough
    // for an overlay marker.
    let _ = fallback;
    waypoints
        .iter()
        .copied()
        .find(|wp| wp.distance_squared(fallback) > 0.04)
        .or_else(|| waypoints.last().copied())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::components::NavMeshAgent;
    use crate::debug::NavDebugFlags;
    use crate::navmesh::NavMeshPolygon;

    #[test]
    fn fan_triangulate_quad_emits_two_triangles() {
        let verts = vec![
            Vec3::ZERO,
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 1.0),
            Vec3::new(0.0, 0.0, 1.0),
        ];
        let mut out = Vec::new();
        fan_triangulate(&verts, [1.0; 4], &mut out);
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn fan_triangulate_degenerate_emits_nothing() {
        let verts = vec![Vec3::ZERO, Vec3::ONE];
        let mut out = Vec::new();
        fan_triangulate(&verts, [1.0; 4], &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn push_circle_xz_has_one_line_per_segment() {
        let mut out = Vec::new();
        push_circle_xz(Vec3::ZERO, 1.0, 12, [1.0; 4], &mut out);
        assert_eq!(out.len(), 12);
    }

    #[test]
    fn push_circle_xz_zero_segments_emits_nothing() {
        let mut out = Vec::new();
        push_circle_xz(Vec3::ZERO, 1.0, 0, [1.0; 4], &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn polygon_fill_color_without_area_colors_uses_index_zero() {
        let cfg = NavDebugConfig::default();
        let c = polygon_fill_color(&cfg, 3, NavDebugFlags::empty());
        // Index 0 is the default walkable blue.
        assert!((c[0] - 0.2 * 1.0).abs() < 1e-4);
    }

    #[test]
    fn polygon_fill_color_with_area_colors_uses_area_index() {
        let cfg = NavDebugConfig::default();
        let c = polygon_fill_color(&cfg, 3, NavDebugFlags::AREA_COLORS);
        // Index 3 is the road green color (g component 0.8).
        assert!((c[1] - 0.8 * 1.0).abs() < 1e-4);
    }

    #[test]
    fn active_polygon_vertices_respects_vertex_count() {
        let vertices = vec![Vec3::ZERO, Vec3::X, Vec3::new(1.0, 0.0, 1.0), Vec3::Z];
        let mut poly = NavMeshPolygon::default();
        poly.vertex_indices = [
            0,
            1,
            2,
            NavMeshPolygon::SENTINEL,
            NavMeshPolygon::SENTINEL,
            NavMeshPolygon::SENTINEL,
        ];
        poly.vertex_count = 3;
        let active = active_polygon_vertices(&poly, &vertices);
        assert_eq!(active.len(), 3);
    }

    #[test]
    fn next_waypoint_returns_destination_when_path_empty() {
        let mut agent = NavMeshAgent::default();
        agent.set_destination(Vec3::new(5.0, 0.0, 0.0));
        let next = next_waypoint(&agent, Vec3::ZERO);
        assert_eq!(next, Some(Vec3::new(5.0, 0.0, 0.0)));
    }

    #[test]
    fn push_obstacle_carve_box_emits_four_lines() {
        let mut out = Vec::new();
        push_obstacle_carve(
            Vec3::ZERO,
            &ObstacleShape::Box {
                half_extents: Vec3::splat(1.0),
            },
            0.5,
            &mut out,
        );
        assert_eq!(out.len(), 4);
    }

    #[test]
    fn push_obstacle_carve_cylinder_emits_ring_segments() {
        let mut out = Vec::new();
        push_obstacle_carve(
            Vec3::ZERO,
            &ObstacleShape::Cylinder {
                radius: 1.0,
                height: 2.0,
            },
            0.5,
            &mut out,
        );
        assert_eq!(out.len(), OBSTACLE_RING_SEGMENTS);
    }
}
