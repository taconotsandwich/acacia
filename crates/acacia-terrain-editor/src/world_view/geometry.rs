//! Where a Terrain2D's shape mesh covers a World View point.

use acacia_ecs::GlobalTransform2D;
use acacia_terrain::terrain2d::{ShapeMesh, ShapeVertex};
use glam::Vec2;

/// Test whether `world_pt` lands in a triangle of a Terrain2D's `mesh`, its
/// fill or any edge or corner batch, placed by `transform` as the render
/// path places it. A degenerate transform is a miss.
pub(super) fn terrain2d_world_hit(world_pt: Vec2, transform: &GlobalTransform2D, mesh: &ShapeMesh) -> bool {
    let affine = transform.affine();
    if affine.matrix2.determinant().abs() < f32::EPSILON {
        return false;
    }
    let local = affine.inverse().transform_point2(world_pt);
    let hits = |vertices: &[ShapeVertex], indices: &[u32]| {
        let corner = |index: u32| vertices.get(index as usize).map(|vertex| vertex.position);
        indices
            .as_chunks::<3>()
            .0
            .iter()
            .any(|&[a, b, c]| match (corner(a), corner(b), corner(c)) {
                (Some(a), Some(b), Some(c)) => triangle_contains(local, a, b, c),
                _ => false,
            })
    };
    hits(&mesh.fill_vertices, &mesh.fill_indices)
        || mesh
            .edge_batches
            .iter()
            .any(|batch| hits(&batch.vertices, &batch.indices))
}

/// Whether `point` lies in triangle `a b c` of either winding, edges
/// included.
fn triangle_contains(point: Vec2, a: Vec2, b: Vec2, c: Vec2) -> bool {
    let sides = [
        (b - a).perp_dot(point - a),
        (c - b).perp_dot(point - b),
        (a - c).perp_dot(point - c),
    ];
    sides.iter().all(|side| *side >= 0.0) || sides.iter().all(|side| *side <= 0.0)
}
