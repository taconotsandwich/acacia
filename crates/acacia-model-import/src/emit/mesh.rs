use super::{Mesh, MeshVertexAttributes, ModelMesh, generate_tangents};
use acacia_mesh::bounds_from_positions;

pub(super) fn build_mesh(mesh: &ModelMesh) -> Mesh {
    let uvs = mesh.uv_sets.first().cloned().unwrap_or_default();
    let vertex_format = if !uvs.is_empty() {
        MeshVertexAttributes::PositionNormalUV
    } else if !mesh.normals.is_empty() {
        MeshVertexAttributes::PositionNormal
    } else {
        MeshVertexAttributes::Position
    };
    acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        positions: mesh.positions.clone(),
        normals: mesh.normals.clone(),
        uvs,
        uv_sets: mesh.uv_sets.clone(),
        colors: mesh.colors.clone(),
        tangents: tangents(mesh),
        indices: mesh.indices.clone(),
        bounds: bounds_from_positions(&mesh.positions),
        vertex_format,
        lods: Vec::new(),
    })
}

pub(crate) fn tangents(mesh: &ModelMesh) -> Vec<[f32; 4]> {
    if !mesh.tangents.is_empty() {
        return mesh.tangents.clone();
    }
    let uvs = mesh.uv_sets.first().map(Vec::as_slice).unwrap_or_default();
    generate_tangents(&mesh.positions, &mesh.normals, uvs, &mesh.indices)
}
