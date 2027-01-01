use super::*;
use acacia_core::{Aabb3D, Vector3};
use acacia_mesh::MeshVertexAttributes;

fn triangle(indices: Vec<u32>, uvs: Vec<[f32; 2]>, colors: Vec<[f32; 4]>) -> Mesh {
    acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        normals: vec![[0.0, 0.0, 1.0]; 3],
        uvs,
        uv_sets: Vec::new(),
        colors,
        tangents: Vec::new(),
        indices,
        bounds: Aabb3D::new(Vector3::ZERO, Vector3::new(1.0, 1.0, 0.0)),
        vertex_format: MeshVertexAttributes::PositionNormal,
        lods: Vec::new(),
    })
}

#[test]
fn mesh_geometry_copies_positions_uvs_and_colors() {
    let mesh = triangle(
        vec![0, 1, 2],
        vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
        vec![[1.0, 0.0, 0.0, 1.0]; 3],
    );
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    build_mesh_geometry(&mesh, &mut vertices, &mut indices);
    assert_eq!(vertices.len(), 3);
    assert_eq!(indices, vec![0, 1, 2]);
    assert_eq!(vertices[1].position, [1.0, 0.0, 0.0]);
    assert_eq!(vertices[2].uv, [0.0, 1.0]);
    assert_eq!(vertices[0].color, [1.0, 0.0, 0.0, 1.0]);
}

#[test]
fn mesh_geometry_defaults_missing_uvs_and_colors() {
    let mesh = triangle(vec![0, 1, 2], Vec::new(), Vec::new());
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    build_mesh_geometry(&mesh, &mut vertices, &mut indices);
    assert_eq!(vertices.len(), 3);
    // Opaque white leaves the emitter's own instance tint untouched.
    assert_eq!(vertices[0].color, [1.0, 1.0, 1.0, 1.0]);
    assert_eq!(vertices[0].uv, [0.0, 0.0]);
}

#[test]
fn mesh_geometry_without_indices_is_a_sequential_triangle_list() {
    let mesh = triangle(Vec::new(), Vec::new(), Vec::new());
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    build_mesh_geometry(&mesh, &mut vertices, &mut indices);
    assert_eq!(indices, vec![0, 1, 2]);
}

#[test]
fn mesh_geometry_rejects_out_of_range_indices() {
    let mesh = triangle(vec![0, 1, 9], Vec::new(), Vec::new());
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    build_mesh_geometry(&mesh, &mut vertices, &mut indices);
    assert!(
        indices.iter().all(|i| (*i as usize) < vertices.len()),
        "no index may point past the uploaded vertices: {indices:?}"
    );
    assert_eq!(indices.len() % 3, 0, "index count must stay triangulated");
}

#[test]
fn mesh_geometry_truncates_a_partial_triangle() {
    let mesh = triangle(vec![0, 1, 2, 0, 1], Vec::new(), Vec::new());
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    build_mesh_geometry(&mesh, &mut vertices, &mut indices);
    assert_eq!(indices, vec![0, 1, 2]);
}
