use acacia_mesh::{Mesh, MeshVertexAttributes, SurfaceVertex};

pub(super) fn build_morphed_vertex_bytes(
    mesh: &Mesh,
    position_deltas: &[[f32; 3]],
    normal_deltas: &[[f32; 3]],
) -> Option<Vec<u8>> {
    let vertex_count = mesh.positions.len();
    if position_deltas.len() != vertex_count {
        return None;
    }
    if matches!(
        mesh.vertex_format,
        MeshVertexAttributes::PositionNormal | MeshVertexAttributes::PositionNormalUv
    ) && normal_deltas.len() != vertex_count
    {
        return None;
    }

    let positions = (0..vertex_count)
        .map(|index| add_vec3(mesh.positions[index], position_deltas[index]))
        .collect::<Vec<_>>();
    let normals = if matches!(
        mesh.vertex_format,
        MeshVertexAttributes::PositionNormal | MeshVertexAttributes::PositionNormalUv
    ) {
        (0..vertex_count)
            .map(|index| {
                add_vec3(
                    mesh.normals.get(index).copied().unwrap_or([0.0, 1.0, 0.0]),
                    normal_deltas[index],
                )
            })
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    let vertices = mesh.surface_vertices_for_geometry(&positions, &normals);
    Some(SurfaceVertex::encode(&vertices))
}

fn add_vec3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

#[cfg(test)]
#[path = "../tests/systems/morph_vertices/mod.rs"]
mod tests;
