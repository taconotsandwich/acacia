use super::*;
use acacia_mesh::BoundingBox;

fn test_mesh() -> Mesh {
    let uvs = vec![[0.0, 0.0], [1.0, 0.0]];
    Mesh {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
        normals: vec![[0.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
        uvs: uvs.clone(),
        uv_sets: vec![uvs],
        colors: vec![[0.25, 0.5, 0.75, 1.0], [1.0, 0.75, 0.5, 1.0]],
        tangents: vec![[1.0, 0.0, 0.0, 1.0]; 2],
        indices: vec![0, 1],
        bounds: BoundingBox {
            min: [0.0, 0.0, 0.0],
            max: [1.0, 0.0, 0.0],
        },
        vertex_format: VertexFormat::PositionNormalUv,
        lods: Vec::new(),
    }
}

fn read_f32(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn renderer() -> SkinnedMeshRenderer3D {
    SkinnedMeshRenderer3D {
        skin_matrices: vec![Mat4::from_translation(Vec3::new(2.0, 0.0, 0.0))],
        influences: vec![
            SkinInfluence {
                joints: [0, 0, 0, 0],
                weights: [1.0, 0.0, 0.0, 0.0],
            };
            2
        ],
        morph_position_deltas: Vec::new(),
        morph_normal_deltas: Vec::new(),
    }
}

#[test]
fn component_name_matches_public_api() {
    assert_eq!(SkinnedMeshRenderer3D::name(), "SkinnedMeshRenderer3D");
}

#[test]
fn builds_vertex_bytes_from_skin_matrices() {
    let bytes = renderer().build_vertex_bytes(&test_mesh()).unwrap();

    assert_eq!(bytes.len(), 128);
    assert_eq!(read_f32(&bytes, 0), 2.0);
    assert_eq!(read_f32(&bytes, 64), 3.0);
    assert_eq!(read_f32(&bytes, 12), 0.0);
    assert_eq!(read_f32(&bytes, 16), 1.0);
    assert_eq!(read_f32(&bytes, 24), 0.0);
    assert_eq!(read_f32(&bytes, 28), 0.0);
    assert_eq!(read_f32(&bytes, 32), 0.25);
    assert_eq!(read_f32(&bytes, 36), 0.5);
    assert_eq!(read_f32(&bytes, 40), 0.75);
    assert_eq!(read_f32(&bytes, 44), 1.0);
    assert_eq!(read_f32(&bytes, 48), 1.0);
    assert_eq!(read_f32(&bytes, 60), 1.0);
}

#[test]
fn applies_morph_deltas_before_skinning() {
    let mut renderer = renderer();
    renderer.morph_position_deltas = vec![[0.25, 0.0, 0.0], [0.0, 0.5, 0.0]];
    renderer.morph_normal_deltas = vec![[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]];

    let bytes = renderer.build_vertex_bytes(&test_mesh()).unwrap();

    assert_eq!(read_f32(&bytes, 0), 2.25);
    assert_eq!(read_f32(&bytes, 64), 3.0);
    assert_eq!(read_f32(&bytes, 68), 0.5);
    assert!((read_f32(&bytes, 80) - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5);
    assert!((read_f32(&bytes, 84) - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-5);
}

#[test]
fn skins_tangents_with_normals_and_preserves_handedness() {
    let mut renderer = renderer();
    renderer.skin_matrices[0] = Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let mut mesh = test_mesh();
    mesh.tangents = vec![[1.0, 0.0, 0.0, -1.0]; 2];

    let bytes = renderer.build_vertex_bytes(&mesh).unwrap();

    assert!((read_f32(&bytes, 12) + 1.0).abs() < 1e-5);
    assert!(read_f32(&bytes, 16).abs() < 1e-5);
    assert!(read_f32(&bytes, 48).abs() < 1e-5);
    assert!((read_f32(&bytes, 52) - 1.0).abs() < 1e-5);
    assert_eq!(read_f32(&bytes, 60), -1.0);
}

#[test]
fn rejects_missing_vertex_influences() {
    let mut renderer = renderer();
    renderer.influences.truncate(1);
    assert!(renderer.build_vertex_bytes(&test_mesh()).is_none());
}

#[test]
fn rejects_zero_weight_vertices() {
    let mut renderer = renderer();
    renderer.influences = vec![SkinInfluence::default(); 2];
    assert!(renderer.build_vertex_bytes(&test_mesh()).is_none());
}
