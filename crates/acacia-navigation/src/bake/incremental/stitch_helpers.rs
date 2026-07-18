use glam::{Vec2, Vec3};

use super::SEAM_SNAP_EPS_SQ;
use crate::bake::carve::polygon_aabb_2d;
use crate::navmesh::NavMeshPolygon;

pub(super) fn clone_area_from_poly(poly: &NavMeshPolygon) -> u8 {
    poly.area
}

pub(super) fn saturate_u8(value: u32) -> u8 {
    value.min(u8::MAX as u32) as u8
}

pub(super) fn intern_with_snap(vertex: Vec3, vertices: &mut Vec<Vec3>) -> u32 {
    for (index, existing) in vertices.iter().enumerate() {
        let delta_x = existing.x - vertex.x;
        let delta_z = existing.z - vertex.z;
        if delta_x * delta_x + delta_z * delta_z < SEAM_SNAP_EPS_SQ {
            return index as u32;
        }
    }
    let index = vertices.len() as u32;
    vertices.push(vertex);
    index
}

pub(super) fn polygon_xz_aabb(poly: &NavMeshPolygon, vertices: &[Vec3]) -> (Vec2, Vec2) {
    polygon_aabb_2d(&polygon_xz(poly, vertices))
}

pub(super) fn polygon_xz(poly: &NavMeshPolygon, vertices: &[Vec3]) -> Vec<Vec2> {
    poly.vertex_indices
        .iter()
        .take(poly.vertex_count.min(6) as usize)
        .filter(|&&index| index != NavMeshPolygon::SENTINEL)
        .filter_map(|&index| vertices.get(index as usize))
        .map(|vertex| Vec2::new(vertex.x, vertex.z))
        .collect()
}

pub(super) fn polygon_centroid_y(poly: &NavMeshPolygon, vertices: &[Vec3]) -> f32 {
    let mut sum = 0.0;
    let mut count = 0;
    for vertex in poly
        .vertex_indices
        .iter()
        .take(poly.vertex_count.min(6) as usize)
        .filter(|&&index| index != NavMeshPolygon::SENTINEL)
        .filter_map(|&index| vertices.get(index as usize))
    {
        sum += vertex.y;
        count += 1;
    }
    if count == 0 {
        0.0
    } else {
        sum / count as f32
    }
}

pub(super) fn bounds_from_vertices(vertices: &[Vec3]) -> (Vec3, Vec3) {
    let Some((first, rest)) = vertices.split_first() else {
        return (Vec3::ZERO, Vec3::ZERO);
    };
    rest.iter().fold((*first, *first), |(min, max), vertex| {
        (min.min(*vertex), max.max(*vertex))
    })
}
