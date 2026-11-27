//! Shared navmesh debug drawing.

use acacia_ecs::system::param::{Res, ResMut};
use acacia_navigation::debug::{
    DebugArc, DebugLine, DebugTri, NavDebugConfig, NavDebugDrawBuffer, NavDebugFlags,
};
use glam::Vec3;

use crate::navmesh::NavMeshPolygon3D;
use crate::resources::NavigationWorld3D;

const COLOR_EDGE: [f32; 4] = [1.0, 1.0, 1.0, 0.8];
const COLOR_LINK: [f32; 4] = [1.0, 0.6, 0.2, 0.9];

/// Populate the debug buffer with dimension-neutral navmesh data. The base
/// package's `clear_nav_debug_draw` empties the buffer first.
pub fn nav_debug_draw_navmesh_3d(
    config: Res<NavDebugConfig>,
    mut buffer: ResMut<NavDebugDrawBuffer>,
    nav_world: Res<NavigationWorld3D>,
) {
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

fn active_polygon_vertices(polygon: &NavMeshPolygon3D, vertices: &[Vec3]) -> Vec<Vec3> {
    let mut active = Vec::with_capacity(polygon.vertex_count as usize);
    for &index in polygon
        .vertex_indices
        .iter()
        .take(polygon.vertex_count as usize)
    {
        if index == NavMeshPolygon3D::SENTINEL {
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
#[path = "../tests/systems/navmesh_debug/mod.rs"]
mod tests;
