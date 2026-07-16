use acacia_mesh::{orthonormalize_tangent, Mesh, VertexFormat};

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
        VertexFormat::PositionNormal | VertexFormat::PositionNormalUv
    ) && (mesh.normals.len() != vertex_count || normal_deltas.len() != vertex_count)
    {
        return None;
    }
    if mesh.vertex_format == VertexFormat::PositionNormalUv && mesh.uvs.len() != vertex_count {
        return None;
    }
    let tangents = if mesh.vertex_format == VertexFormat::PositionNormalUv {
        let tangents = mesh.resolved_tangents();
        if tangents.len() != vertex_count {
            return None;
        }
        tangents
    } else {
        Vec::new()
    };

    let mut bytes = Vec::with_capacity(mesh.interleaved_vertex_data().len());
    for index in 0..vertex_count {
        push_f32x3(
            &mut bytes,
            add_vec3(mesh.positions[index], position_deltas[index]),
        );
        let mut morphed_normal = None;
        if matches!(
            mesh.vertex_format,
            VertexFormat::PositionNormal | VertexFormat::PositionNormalUv
        ) {
            let normal =
                glam::Vec3::from_array(add_vec3(mesh.normals[index], normal_deltas[index]));
            let normal = normal.try_normalize().unwrap_or(glam::Vec3::Y);
            push_f32x3(&mut bytes, normal.to_array());
            morphed_normal = Some(normal);
        }
        if mesh.vertex_format == VertexFormat::PositionNormalUv {
            push_f32x2(&mut bytes, mesh.uvs[index]);
            push_f32x4(
                &mut bytes,
                mesh.colors
                    .get(index)
                    .copied()
                    .unwrap_or([1.0, 1.0, 1.0, 1.0]),
            );
            push_f32x4(
                &mut bytes,
                orthonormalize_tangent(morphed_normal?.to_array(), tangents[index]),
            );
        }
    }
    Some(bytes)
}

fn add_vec3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn push_f32x3(bytes: &mut Vec<u8>, values: [f32; 3]) {
    for value in values {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
}

fn push_f32x2(bytes: &mut Vec<u8>, values: [f32; 2]) {
    for value in values {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
}

fn push_f32x4(bytes: &mut Vec<u8>, values: [f32; 4]) {
    for value in values {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_mesh::{BoundingBox, VertexFormat};

    #[test]
    fn morph_output_preserves_canonical_tangent_stream() {
        let mesh = Mesh {
            positions: vec![[0.0, 0.0, 0.0]],
            normals: vec![[0.0, 1.0, 0.0]],
            uvs: vec![[0.0, 0.0]],
            uv_sets: vec![vec![[0.0, 0.0]]],
            colors: vec![[0.25, 0.5, 0.75, 1.0]],
            tangents: vec![[1.0, 0.0, 0.0, -1.0]],
            indices: vec![0],
            bounds: BoundingBox {
                min: [0.0; 3],
                max: [0.0; 3],
            },
            vertex_format: VertexFormat::PositionNormalUv,
            lods: Vec::new(),
        };

        let bytes =
            build_morphed_vertex_bytes(&mesh, &[[0.0, 0.0, 0.0]], &[[0.0, 0.0, 1.0]]).unwrap();

        assert_eq!(bytes.len(), 64);
        assert_eq!(read_f32(&bytes, 32), 0.25);
        assert_eq!(read_f32(&bytes, 48), 1.0);
        assert_eq!(read_f32(&bytes, 60), -1.0);
    }

    fn read_f32(bytes: &[u8], offset: usize) -> f32 {
        f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
    }
}
