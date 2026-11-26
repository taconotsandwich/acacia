use glam::Vec2;

use crate::bake::BakeError2D;
use crate::navmesh::NavMesh2D;

pub(crate) fn build_mesh(
    agent_type_id: u32,
    polygons: Vec<(Vec<Vec2>, u8)>,
    max_verts: u8,
) -> Result<NavMesh2D, BakeError2D> {
    let mut vertices: Vec<Vec2> = polygons
        .iter()
        .flat_map(|(points, _)| points.iter().copied())
        .collect();
    vertices.sort_by(|a, b| a.x.total_cmp(&b.x).then_with(|| a.y.total_cmp(&b.y)));
    vertices.dedup();
    let mut linked = Vec::new();
    for (points, area) in polygons {
        let mut boundary = Vec::new();
        for (&a, &b) in points
            .iter()
            .zip(points.iter().cycle().skip(1))
            .take(points.len())
        {
            let edge = (b - a).as_dvec2();
            let mut on_edge = vec![(0.0, a)];
            for &point in &vertices {
                let offset = (point - a).as_dvec2();
                let along = offset.dot(edge);
                if offset.perp_dot(edge) == 0.0 && along > 0.0 && along < edge.length_squared() {
                    on_edge.push((along, point));
                }
            }
            on_edge.sort_by(|a, b| a.0.total_cmp(&b.0));
            boundary.extend(on_edge.into_iter().map(|(_, point)| point));
        }
        if boundary.len() <= usize::from(max_verts) {
            linked.push((boundary, area));
        } else {
            // Preserve every seam vertex when the polygon needs splitting.
            let center: Vec2 = boundary.iter().copied().sum::<Vec2>() / boundary.len() as f32;
            for (&a, &b) in boundary
                .iter()
                .zip(boundary.iter().cycle().skip(1))
                .take(boundary.len())
            {
                linked.push((vec![center, a, b], area));
            }
        }
    }
    NavMesh2D::from_convex_polygons(agent_type_id, &linked)
}
