use glam::{Vec2, Vec3};

use crate::navmesh::NavMeshPolygon;

pub(crate) fn polygon_aabb_2d(poly: &[Vec2]) -> (Vec2, Vec2) {
    let mut min = Vec2::splat(f32::INFINITY);
    let mut max = Vec2::splat(f32::NEG_INFINITY);
    for vertex in poly {
        min = min.min(*vertex);
        max = max.max(*vertex);
    }
    if !min.is_finite() || !max.is_finite() {
        (Vec2::ZERO, Vec2::ZERO)
    } else {
        (min, max)
    }
}

pub(crate) fn polygon_overlaps_2d(a: &[Vec2], b: &[Vec2]) -> bool {
    a.len() >= 3 && b.len() >= 3 && no_separating_axis(a, b) && no_separating_axis(b, a)
}

pub(super) fn polygon_centroid_y(poly: &NavMeshPolygon, vertices: &[Vec3]) -> f32 {
    let mut sum = 0.0;
    let mut count = 0;
    for vertex_index in poly
        .vertex_indices
        .iter()
        .take(poly.vertex_count.min(6) as usize)
        .filter(|&&vertex_index| vertex_index != NavMeshPolygon::SENTINEL)
    {
        if let Some(vertex) = vertices.get(*vertex_index as usize) {
            sum += vertex.y;
            count += 1;
        }
    }
    if count == 0 {
        0.0
    } else {
        sum / count as f32
    }
}

fn no_separating_axis(subject: &[Vec2], other: &[Vec2]) -> bool {
    for index in 0..subject.len() {
        let edge = subject[(index + 1) % subject.len()] - subject[index];
        let axis = Vec2::new(edge.y, -edge.x);
        if axis.length_squared() < 1e-12 {
            continue;
        }

        let (subject_min, subject_max) = project_polygon(subject, axis);
        let (other_min, other_max) = project_polygon(other, axis);
        if subject_max < other_min - 1e-5 || other_max < subject_min - 1e-5 {
            return false;
        }
    }
    true
}

fn project_polygon(poly: &[Vec2], axis: Vec2) -> (f32, f32) {
    let mut min = f32::INFINITY;
    let mut max = f32::NEG_INFINITY;
    for vertex in poly {
        let projection = vertex.dot(axis);
        min = min.min(projection);
        max = max.max(projection);
    }
    (min, max)
}
