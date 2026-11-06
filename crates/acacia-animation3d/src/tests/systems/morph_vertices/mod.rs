use super::*;
use acacia_mesh::{BoundingBox, SURFACE_VERTEX_STRIDE, VertexFormat};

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

    let bytes = build_morphed_vertex_bytes(&mesh, &[[0.0, 0.0, 0.0]], &[[0.0, 0.0, 1.0]]).unwrap();

    assert_eq!(bytes.len() as u64, SURFACE_VERTEX_STRIDE);
    assert_eq!(read_f32(&bytes, 32), 0.25);
    assert_eq!(read_f32(&bytes, 48), 1.0);
    assert_eq!(read_f32(&bytes, 60), -1.0);
}

#[test]
fn position_normal_morph_output_uses_canonical_stride() {
    let mesh = Mesh {
        positions: vec![[1.0, 2.0, 3.0]],
        normals: vec![[0.0, 1.0, 0.0]],
        uvs: Vec::new(),
        uv_sets: Vec::new(),
        colors: Vec::new(),
        tangents: Vec::new(),
        indices: vec![0],
        bounds: BoundingBox {
            min: [1.0, 2.0, 3.0],
            max: [1.0, 2.0, 3.0],
        },
        vertex_format: VertexFormat::PositionNormal,
        lods: Vec::new(),
    };

    let bytes = build_morphed_vertex_bytes(&mesh, &[[2.0, -1.0, 0.5]], &[[0.0, 0.0, 1.0]]).unwrap();

    assert_eq!(bytes.len() as u64, SURFACE_VERTEX_STRIDE);
    assert_eq!(read_f32(&bytes, 0), 3.0);
    assert_eq!(read_f32(&bytes, 4), 1.0);
    assert_eq!(read_f32(&bytes, 8), 3.5);
    let expected_normal_component = std::f32::consts::FRAC_1_SQRT_2;
    assert_eq!(read_f32(&bytes, 12), 0.0);
    assert!((read_f32(&bytes, 16) - expected_normal_component).abs() < 1e-6);
    assert!((read_f32(&bytes, 20) - expected_normal_component).abs() < 1e-6);
    assert_eq!(read_f32(&bytes, 24), 0.0);
    assert_eq!(read_f32(&bytes, 28), 0.0);
}

fn read_f32(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}
