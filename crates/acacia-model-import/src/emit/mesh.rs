use super::{BoundingBox, Mesh, ModelMesh, VertexFormat, generate_tangents};

pub(super) fn build_mesh(mesh: &ModelMesh) -> Mesh {
    let uvs = mesh.uv_sets.first().cloned().unwrap_or_default();
    let vertex_format = if !uvs.is_empty() {
        VertexFormat::PositionNormalUv
    } else if !mesh.normals.is_empty() {
        VertexFormat::PositionNormal
    } else {
        VertexFormat::Position
    };
    Mesh {
        positions: mesh.positions.clone(),
        normals: mesh.normals.clone(),
        uvs,
        uv_sets: mesh.uv_sets.clone(),
        colors: mesh.colors.clone(),
        tangents: tangents(mesh),
        indices: mesh.indices.clone(),
        bounds: compute_bounds(&mesh.positions),
        vertex_format,
        lods: Vec::new(),
    }
}

pub(crate) fn tangents(mesh: &ModelMesh) -> Vec<[f32; 4]> {
    if !mesh.tangents.is_empty() {
        return mesh.tangents.clone();
    }
    let uvs = mesh.uv_sets.first().map(Vec::as_slice).unwrap_or_default();
    generate_tangents(&mesh.positions, &mesh.normals, uvs, &mesh.indices)
}

fn compute_bounds(positions: &[[f32; 3]]) -> BoundingBox {
    if positions.is_empty() {
        return BoundingBox {
            min: [0.0; 3],
            max: [0.0; 3],
        };
    }
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for position in positions {
        for axis in 0..3 {
            min[axis] = min[axis].min(position[axis]);
            max[axis] = max[axis].max(position[axis]);
        }
    }
    BoundingBox { min, max }
}
