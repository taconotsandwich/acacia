use super::*;

#[cfg(feature = "render")]
#[test]
fn surface_vertex_layout_is_canonical() {
    let layout = SurfaceVertex::layout();
    assert_eq!(SURFACE_VERTEX_STRIDE, 72);
    assert_eq!(layout.array_stride, 72);
    assert_eq!(layout.attributes.len(), 6);
    assert_eq!(layout.attributes[4].offset, 48);
    assert_eq!(layout.attributes[4].shader_location, 4);
}

#[test]
fn generated_tangents_preserve_mirrored_handedness() {
    let tangents = generate_tangents(
        &[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        &[[0.0, 0.0, 1.0]; 3],
        &[[0.0, 0.0], [0.0, 1.0], [1.0, 0.0]],
        &[0, 1, 2],
    );
    assert_eq!(tangents.len(), 3);
    assert!(tangents.iter().all(|tangent| tangent[3] < 0.0));
}

#[test]
fn normals_follow_deformed_triangle() {
    let normals = generate_normals(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]], &[0, 1, 2]);
    assert!(normals.iter().all(|normal| *normal == [0.0, -1.0, 0.0]));
}

#[test]
fn canonical_vertices_keep_material_and_lightmap_uvs_independent() {
    let mut mesh = crate::primitives::cube_mesh();
    mesh.positions = vec![[0.0; 3], [1.0, 0.0, 0.0]];
    mesh.indices.clear();
    mesh.normals = vec![[0.0, 1.0, 0.0]; 2];
    mesh.tangents.clear();
    mesh.vertex_format = MeshVertexAttributes::PositionNormalUV;
    mesh.uvs = vec![[0.1, 0.2], [0.3, 0.4]];
    mesh.uv_sets = vec![mesh.uvs.clone(), vec![[0.25, 0.75], [0.5, 1.0]]];
    let vertices = mesh.surface_vertices();
    assert_eq!(vertices[0].uv, [0.1, 0.2]);
    assert_eq!(vertices[0].lightmap_uv, [0.25, 0.75]);
    assert_eq!(vertices[1].lightmap_uv, [0.5, 1.0]);
    mesh.uv_sets[1].pop();
    assert!(
        mesh.surface_vertices()
            .iter()
            .all(|vertex| vertex.lightmap_uv == [0.0; 2])
    );
}

const SKEW_POSITIONS: [[f32; 3]; 3] = [[1.0, 2.0, 3.0], [1.0, 7.0, 7.0], [-4.0, 7.0, 5.0]];
const SKEW_UVS: [[f32; 2]; 3] = [[2.0, 3.0], [4.0, 4.0], [3.0, 6.0]];

#[test]
fn skew_uv_gradients_accumulate_both_surface_directions() {
    let mut tangents = [[0.0; 3]; 3];
    let mut bitangents = [[0.0; 3]; 3];
    accumulate_tangent(&mut tangents, &mut bitangents, &SKEW_POSITIONS, &SKEW_UVS, 0, 1, 2);

    assert_eq!(tangents, [[1.0, 2.0, 2.0]; 3]);
    assert_eq!(bitangents, [[-2.0, 1.0, 0.0]; 3]);
}

#[test]
fn skew_surface_normals_and_tangents_match_the_geometric_basis() {
    let expected_normal = glam::Vec3::new(-2.0, -4.0, 5.0).normalize();
    let normals = generate_normals(&SKEW_POSITIONS, &[0, 1, 2]);
    for normal in &normals {
        assert!((glam::Vec3::from_array(*normal) - expected_normal).length() < 1e-6);
    }
    for (uvs, direction, handedness) in [
        (SKEW_UVS, glam::Vec3::new(1.0, 2.0, 2.0) / 3.0, 1.0),
        (
            SKEW_UVS.map(|[u, v]| [-u, v]),
            glam::Vec3::new(-1.0, -2.0, -2.0) / 3.0,
            -1.0,
        ),
    ] {
        let tangents = generate_tangents(&SKEW_POSITIONS, &normals, &uvs, &[0, 1, 2]);
        assert_eq!(tangents.len(), 3);
        for [x, y, z, w] in tangents {
            assert!((glam::Vec3::new(x, y, z) - direction).length() < 1e-6);
            assert_eq!(w, handedness);
        }
    }
}

#[test]
fn tangent_generation_ignores_a_triangle_with_any_out_of_range_corner() {
    let positions = [[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let normals = [[0.0, 0.0, 1.0]; 3];
    let uvs = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]];
    for indices in [[3, 1, 2], [0, 3, 2], [0, 1, 3]] {
        assert_eq!(
            generate_tangents(&positions, &normals, &uvs, &indices),
            vec![[1.0, 0.0, 0.0, 1.0]; 3]
        );
    }
}

#[test]
fn position_only_mesh_preserves_supplied_uvs() {
    let mesh = Mesh {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        uvs: vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
        indices: vec![0, 1, 2],
        vertex_format: MeshVertexAttributes::Position,
        ..Default::default()
    };

    let vertices = mesh.surface_vertices();
    assert_eq!(vertices[0].uv, [0.0, 0.0]);
    assert_eq!(vertices[1].uv, [1.0, 0.0]);
    assert_eq!(vertices[2].uv, [0.0, 1.0]);
    assert_eq!(vertices[0].normal, [0.0, 0.0, 1.0]);
}

#[test]
fn vertex_attributes_save_under_their_variant_names() {
    for (attributes, name) in [
        (MeshVertexAttributes::Position, "Position"),
        (MeshVertexAttributes::PositionNormal, "PositionNormal"),
        (MeshVertexAttributes::PositionNormalUV, "PositionNormalUV"),
    ] {
        let saved = acacia_binary::to_value(attributes).expect("vertex attributes serialize");
        assert_eq!(saved.as_str(), Some(name));
        let loaded: MeshVertexAttributes = acacia_binary::from_value(saved).expect("vertex attributes deserialize");
        assert_eq!(loaded, attributes);
    }
}
