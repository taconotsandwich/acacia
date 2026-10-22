//! The fill of a closed shape: the outline inset along its joint normals and
//! triangulated, with texel coordinates from the local position.

use glam::Vec2;

use super::mesh::{mitre, outer_normal, FlatOutline, ShapeVertex};

/// Triangulates the closed outline inset by `offset` world units (negative
/// grows it). The uv of a vertex is its position times `pixels_per_unit`.
/// An outline the triangulator refuses gives no fill.
pub(super) fn build_fill(
    outline: &FlatOutline,
    offset: f32,
    pixels_per_unit: f32,
) -> (Vec<ShapeVertex>, Vec<u32>) {
    // Each segment's samples without its end point, which the next segment
    // starts at; the closing segment ends at the first point.
    let ring: Vec<Vec2> = outline
        .segments
        .iter()
        .flat_map(|segment| &segment.samples[..segment.samples.len() - 1])
        .copied()
        .collect();
    let n = ring.len();
    if n < 3 {
        return (Vec::new(), Vec::new());
    }
    let side = |i: usize| outer_normal(ring[(i + 1) % n] - ring[i], true);
    let positions: Vec<Vec2> = (0..n)
        .map(|i| ring[i] - mitre(side((i + n - 1) % n), side(i)) * offset)
        .collect();

    let flat: Vec<f64> = positions
        .iter()
        .flat_map(|p| [f64::from(p.x), f64::from(p.y)])
        .collect();
    let Ok(triangles) = earcutr::earcut(&flat, &[], 2) else {
        return (Vec::new(), Vec::new());
    };
    let vertices = positions
        .iter()
        .map(|&position| ShapeVertex {
            position,
            uv: position * pixels_per_unit,
            tangent: Vec2::X,
            bitangent: Vec2::Y,
        })
        .collect();
    // Ring indices are below the sample count, which a u32 always holds.
    let indices = triangles.into_iter().map(|index| index as u32).collect();
    (vertices, indices)
}
