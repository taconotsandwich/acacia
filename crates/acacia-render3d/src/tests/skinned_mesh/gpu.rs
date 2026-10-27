use super::*;
use acacia_mesh::{BoundingBox, VertexFormat};
use glam::Vec3;

fn test_mesh(vertex_format: VertexFormat) -> Mesh {
    let has_normals = !matches!(vertex_format, VertexFormat::Position);
    let has_uvs = matches!(vertex_format, VertexFormat::PositionNormalUv);
    let uvs = if has_uvs {
        vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]
    } else {
        Vec::new()
    };
    Mesh {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
        normals: if has_normals {
            vec![[0.0, 1.0, 0.0]; 3]
        } else {
            Vec::new()
        },
        uvs: uvs.clone(),
        uv_sets: if has_uvs { vec![uvs] } else { Vec::new() },
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0, 1, 2],
        bounds: BoundingBox {
            min: [0.0, 0.0, 0.0],
            max: [1.0, 0.0, 1.0],
        },
        vertex_format,
        lods: Vec::new(),
    }
}

fn test_renderer() -> SkinnedMeshRenderer3D {
    let mut renderer = SkinnedMeshRenderer3D::default();
    renderer.set_skinning(
        vec![glam::Mat4::from_translation(Vec3::new(2.0, 0.0, 0.0))],
        vec![
            SkinInfluence {
                joints: [0, 0, 0, 0],
                weights: [1.0, 0.0, 0.0, 0.0],
            };
            3
        ],
    );
    renderer
}

#[test]
fn packed_layout_is_tightly_partitioned() {
    let layout = DeformationInputLayout::new(2, 3);
    assert_eq!(layout.influence_words, 0);
    assert_eq!(layout.morph_position_words, 12);
    assert_eq!(layout.morph_normal_words, 18);
    assert_eq!(layout.matrix_words, 24);
    assert_eq!(layout.total_words, 72);
}

#[test]
fn influence_packing_preserves_joint_and_weight_bits() {
    let influence = SkinInfluence {
        joints: [1, 2, 65_534, 65_535],
        weights: [0.1, 0.2, 0.3, 0.4],
    };
    let words = pack_influences(&[influence]);
    assert_eq!(words[0], 1 | (2 << 16));
    assert_eq!(words[1], 65_534 | (65_535 << 16));
    assert_eq!(&words[2..], &influence.weights.map(f32::to_bits));
}

#[test]
fn short_morph_inputs_are_zero_padded() {
    let words = pack_deltas(&[[1.0, 2.0, 3.0]], 2);
    assert_eq!(
        &words[..3],
        &[1.0f32.to_bits(), 2.0f32.to_bits(), 3.0f32.to_bits()]
    );
    assert_eq!(&words[3..], &[0, 0, 0]);
}

#[test]
fn packed_inputs_preserve_morphs_and_column_major_skin_matrices() {
    let mut renderer = test_renderer();
    renderer.set_morph_deltas(
        vec![[0.25, 0.0, 0.0], [0.0, 0.5, 0.0]],
        vec![[0.0, 0.0, 1.0]],
    );
    let layout = DeformationInputLayout::new(3, 1);
    let words = pack_deformation_inputs(&renderer, 3, layout);

    assert_eq!(words[layout.morph_position_words], 0.25f32.to_bits());
    assert_eq!(words[layout.morph_position_words + 4], 0.5f32.to_bits());
    assert_eq!(words[layout.morph_normal_words + 2], 1.0f32.to_bits());
    assert_eq!(words[layout.matrix_words + 12], 2.0f32.to_bits());
    assert_eq!(words[layout.matrix_words + 15], 1.0f32.to_bits());
}

#[test]
fn deformation_params_match_packed_word_offsets() {
    let renderer = test_renderer();
    let layout = DeformationInputLayout::new(3, 1);
    let params = deformation_params(3, &renderer, layout);
    assert_eq!(std::mem::size_of::<DeformationParams>(), 32);
    assert_eq!(params.vertex_count, 3);
    assert_eq!(params.vertex_words as u64 * 4, SURFACE_VERTEX_STRIDE);
    assert_eq!(params.matrix_count, 1);
    assert_eq!(
        params.morph_position_offset,
        layout.morph_position_words as u32
    );
    assert_eq!(params.morph_normal_offset, layout.morph_normal_words as u32);
    assert_eq!(params.matrix_offset, layout.matrix_words as u32);
}

#[test]
fn deformation_validation_rejects_mismatched_or_invalid_inputs() {
    let mesh = test_mesh(VertexFormat::PositionNormalUv);
    let mut renderer = test_renderer();
    assert!(valid_deformation_inputs(&mesh, &renderer));

    renderer.set_influences(vec![SkinInfluence::default(); 3]);
    assert!(!valid_deformation_inputs(&mesh, &renderer));

    let mut renderer = test_renderer();
    renderer.set_influences(renderer.influences()[..2].to_vec());
    assert!(!valid_deformation_inputs(&mesh, &renderer));

    let mut renderer = test_renderer();
    renderer.set_skin_matrices(vec![glam::Mat4::from_cols_array(&[f32::NAN; 16])]);
    assert!(!valid_deformation_inputs(&mesh, &renderer));

    let mut renderer = test_renderer();
    renderer.set_morph_deltas(vec![[f32::INFINITY, 0.0, 0.0]], Vec::new());
    assert!(!valid_deformation_inputs(&mesh, &renderer));
}
