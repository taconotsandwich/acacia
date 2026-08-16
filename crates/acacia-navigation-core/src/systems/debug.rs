//! Shared navmesh debug drawing.

use acacia_ecs::system::param::{Res, ResMut};
use glam::Vec3;

use crate::debug::{
    DebugArc, DebugLine, DebugTri, NavDebugConfig, NavDebugDrawBuffer, NavDebugFlags,
};
use crate::navmesh::NavMeshPolygon;
use crate::resources::NavigationWorld;

const COLOR_EDGE: [f32; 4] = [1.0, 1.0, 1.0, 0.8];
const COLOR_LINK: [f32; 4] = [1.0, 0.6, 0.2, 0.9];

/// Clear and populate the debug buffer with dimension-neutral navmesh data.
pub fn nav_debug_draw(
    config: Res<NavDebugConfig>,
    mut buffer: ResMut<NavDebugDrawBuffer>,
    nav_world: Res<NavigationWorld>,
) {
    buffer.clear();
    if !config.enabled {
        return;
    }

    let flags = config.flags;
    if flags.intersects(
        NavDebugFlags::WALKABLE_POLYGONS
            | NavDebugFlags::POLYGON_EDGES
            | NavDebugFlags::OFF_MESH_LINKS
            | NavDebugFlags::NAVMESH_WIREFRAME,
    ) {
        for agent_type_id in nav_world.loaded_agent_types() {
            let query = match nav_world.get_query(agent_type_id) {
                Some(query) => query,
                None => continue,
            };
            let mesh = query.navmesh();
            let vertices = mesh.vertices();
            for polygon in mesh.polygons() {
                let active = active_polygon_vertices(polygon, vertices);
                if active.len() < 3 {
                    continue;
                }
                if flags.contains(NavDebugFlags::WALKABLE_POLYGONS) {
                    let color = polygon_fill_color(&config, polygon.area, flags);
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
}

fn active_polygon_vertices(polygon: &NavMeshPolygon, vertices: &[Vec3]) -> Vec<Vec3> {
    let mut active = Vec::with_capacity(polygon.vertex_count as usize);
    for &index in polygon
        .vertex_indices
        .iter()
        .take(polygon.vertex_count as usize)
    {
        if index == NavMeshPolygon::SENTINEL {
            break;
        }
        if let Some(vertex) = vertices.get(index as usize) {
            active.push(*vertex);
        }
    }
    active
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
    if vertices.len() < 3 {
        return;
    }
    let anchor = vertices[0];
    for window in vertices[1..].windows(2) {
        output.push(DebugTri {
            a: anchor,
            b: window[0],
            c: window[1],
            color,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fan_triangulate_quad_emits_two_triangles() {
        let vertices = vec![Vec3::ZERO, Vec3::X, Vec3::new(1.0, 0.0, 1.0), Vec3::Z];
        let mut output = Vec::new();
        fan_triangulate(&vertices, [1.0; 4], &mut output);
        assert_eq!(output.len(), 2);
    }

    #[test]
    fn fan_triangulate_degenerate_emits_nothing() {
        let mut output = Vec::new();
        fan_triangulate(&[Vec3::ZERO, Vec3::ONE], [1.0; 4], &mut output);
        assert!(output.is_empty());
    }

    #[test]
    fn polygon_fill_color_uses_requested_area() {
        let config = NavDebugConfig::default();
        let color = polygon_fill_color(&config, 3, NavDebugFlags::AREA_COLORS);
        assert!((color[1] - 0.8).abs() < 1e-4);
    }

    #[test]
    fn polygon_fill_color_without_area_colors_uses_default() {
        let config = NavDebugConfig::default();
        let color = polygon_fill_color(&config, 3, NavDebugFlags::empty());
        assert!((color[0] - 0.2).abs() < 1e-4);
    }

    #[test]
    fn active_polygon_vertices_respects_vertex_count() {
        let vertices = vec![Vec3::ZERO, Vec3::X, Vec3::new(1.0, 0.0, 1.0), Vec3::Z];
        let polygon = NavMeshPolygon {
            vertex_indices: [
                0,
                1,
                2,
                NavMeshPolygon::SENTINEL,
                NavMeshPolygon::SENTINEL,
                NavMeshPolygon::SENTINEL,
            ],
            vertex_count: 3,
            ..Default::default()
        };
        assert_eq!(active_polygon_vertices(&polygon, &vertices).len(), 3);
    }
}
