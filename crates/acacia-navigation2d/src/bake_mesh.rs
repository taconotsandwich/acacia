use acacia_navigation::agent_type::NavAgentTypeId;
use glam::Vec2;

use crate::bake::BakeError2D;
use crate::nav_mesh::NavMesh2D;

pub(crate) fn build_mesh(
    agent_type_id: NavAgentTypeId,
    polygons: Vec<(Vec<Vec2>, u8)>,
    max_verts: u8,
) -> Result<NavMesh2D, BakeError2D> {
    let mut vertices: Vec<Vec2> = polygons.iter().flat_map(|(points, _)| points.iter().copied()).collect();
    vertices.sort_by(|a, b| a.x.total_cmp(&b.x).then_with(|| a.y.total_cmp(&b.y)));
    vertices.dedup();
    let max_verts = usize::from(max_verts);
    let mut linked = Vec::new();
    for (points, area) in polygons {
        let mut boundary = Vec::new();
        for (&a, &b) in points.iter().zip(points.iter().cycle().skip(1)).take(points.len()) {
            let a_d = a.as_dvec2();
            let edge = b.as_dvec2() - a_d;
            let mut on_edge = vec![(0.0, a)];
            for &point in &vertices {
                let offset = point.as_dvec2() - a_d;
                let along = offset.dot(edge);
                if offset.perp_dot(edge) == 0.0 && along > 0.0 && along < edge.length_squared() {
                    on_edge.push((along, point));
                }
            }
            on_edge.sort_by(|a, b| a.0.total_cmp(&b.0));
            boundary.extend(on_edge.into_iter().map(|(_, point)| point));
        }
        split_convex_boundary(boundary, max_verts, area, &mut linked);
    }
    NavMesh2D::from_convex_polygons(agent_type_id, &linked)
}

/// Split a convex CCW boundary with collinear seam vertices along existing
/// interior diagonals until every piece has at most `max_verts` vertices.
/// Keeping only boundary vertices avoids Steiner points that can round off the
/// fixed-point grid or collapse thin polygons into zero-area fan triangles.
fn split_convex_boundary(boundary: Vec<Vec2>, max_verts: usize, area: u8, out: &mut Vec<(Vec<Vec2>, u8)>) {
    if boundary.len() <= max_verts {
        out.push((boundary, area));
        return;
    }
    let Some((left, right)) = split_by_chord(&boundary) else {
        out.push((boundary, area));
        return;
    };
    split_convex_boundary(left, max_verts, area, out);
    split_convex_boundary(right, max_verts, area, out);
}

/// Find a balanced diagonal `(start, start + span)` whose two halves both have
/// strictly positive area. Every convex polygon with at least four vertices and
/// positive area has at least two valid chords at `span = count / 2`.
fn split_by_chord(points: &[Vec2]) -> Option<(Vec<Vec2>, Vec<Vec2>)> {
    let count = points.len();
    let span = count / 2;
    let left_len = span + 1;
    let right_len = count - span + 1;
    let start = (0..count).find(|&start| {
        chain_twice_area(points, start, left_len) > 0.0
            && chain_twice_area(points, (start + span) % count, right_len) > 0.0
    })?;
    let left = (0..left_len).map(|offset| points[(start + offset) % count]).collect();
    let right = (0..right_len)
        .map(|offset| points[(start + span + offset) % count])
        .collect();
    Some((left, right))
}

/// Twice the signed area of the cyclic chain starting at `start` with `len`
/// vertices, computed in `f64` relative to `points[start]`.
fn chain_twice_area(points: &[Vec2], start: usize, len: usize) -> f64 {
    let count = points.len();
    let origin = points[start].as_dvec2();
    (1..len - 1)
        .map(|offset| {
            let a = points[(start + offset) % count].as_dvec2() - origin;
            let b = points[(start + offset + 1) % count].as_dvec2() - origin;
            a.perp_dot(b)
        })
        .sum()
}

#[cfg(test)]
#[path = "tests/bake_mesh.rs"]
mod tests;
