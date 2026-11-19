use super::*;
use acacia_mesh::{BoundingBox, Mesh, SURFACE_VERTEX_STRIDE, VertexFormat};
use glam::{Mat4, Vec3};

mod bounds;

fn read_f32(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn renderer() -> SkinnedMeshRenderer3D {
    let mut renderer = SkinnedMeshRenderer3D::default();
    renderer.set_skinning(
        vec![Mat4::from_translation(Vec3::new(2.0, 0.0, 0.0))],
        vec![
            SkinInfluence {
                joints: [0, 0, 0, 0],
                weights: [1.0, 0.0, 0.0, 0.0],
            };
            2
        ],
    );
    renderer
}

#[test]
fn component_name_matches_public_api() {
    assert_eq!(SkinnedMeshRenderer3D::name(), "SkinnedMeshRenderer3D");
}

fn triangle_mesh(vertex_format: VertexFormat) -> Mesh {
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

fn triangle_renderer() -> SkinnedMeshRenderer3D {
    let mut renderer = SkinnedMeshRenderer3D::default();
    renderer.set_skinning(
        vec![Mat4::from_translation(Vec3::new(2.0, 0.0, 0.0))],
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

/// GPU deformation reads the mesh's canonical bind-pose stream, so every
/// authored vertex format must provide the same output stride.
#[test]
fn every_vertex_format_builds_canonical_surface_vertex_bytes() {
    let stride = SURFACE_VERTEX_STRIDE as usize;
    for vertex_format in [
        VertexFormat::Position,
        VertexFormat::PositionNormal,
        VertexFormat::PositionNormalUv,
    ] {
        let mesh = triangle_mesh(vertex_format);
        let renderer = triangle_renderer();
        let bytes = mesh.interleaved_vertex_data();

        assert_eq!(
            bytes.len(),
            mesh.positions.len() * stride,
            "{vertex_format:?} skinned bytes must match the canonical stride"
        );
        assert!(gpu::valid_deformation_inputs(&mesh, &renderer));
        assert_eq!(read_f32(&bytes, 0), 0.0);
        assert_eq!(read_f32(&bytes, stride), 1.0);
        assert_eq!(read_f32(&bytes, 2 * stride), 0.0);
        assert_eq!(read_f32(&bytes, 2 * stride + 8), 1.0);
    }
}

/// A position-only bind pose still supplies generated normals for the GPU
/// deformation shader to transform.
#[test]
fn position_only_meshes_supply_bind_pose_normals() {
    let stride = SURFACE_VERTEX_STRIDE as usize;
    let mesh = triangle_mesh(VertexFormat::Position);
    let bytes = mesh.interleaved_vertex_data();

    for index in 0..mesh.positions.len() {
        let normal = index * stride + 12;
        assert_eq!(read_f32(&bytes, normal), 0.0);
        assert!((read_f32(&bytes, normal + 4).abs() - 1.0).abs() < 1e-6);
        assert_eq!(read_f32(&bytes, normal + 8), 0.0);
    }
}

#[test]
fn geometry_revision_changes_only_when_render_inputs_change() {
    let mut renderer = renderer();
    let initial = renderer.geometry_revision();
    let initial_matrix_input = renderer.skin_matrices_revision();
    let initial_influence_input = renderer.influences_revision();
    let initial_morph_input = renderer.morph_revision();
    let matrices = renderer.skin_matrices().to_vec();
    let influences = renderer.influences().to_vec();

    renderer.set_skinning(matrices.clone(), influences.clone());
    assert_eq!(renderer.geometry_revision(), initial);
    assert_eq!(renderer.skin_matrices_revision(), initial_matrix_input);
    assert_eq!(renderer.influences_revision(), initial_influence_input);

    renderer.set_skin_matrices(vec![Mat4::IDENTITY]);
    let after_skinning = renderer.geometry_revision();
    assert_ne!(after_skinning, initial);
    assert_ne!(renderer.skin_matrices_revision(), initial_matrix_input);

    renderer.set_skin_matrices(vec![Mat4::IDENTITY]);
    renderer.set_influences(influences);
    assert_eq!(renderer.geometry_revision(), after_skinning);

    renderer.set_morph_deltas(vec![[0.1, 0.0, 0.0]; 2], Vec::new());
    assert_ne!(renderer.geometry_revision(), after_skinning);
    assert_ne!(renderer.morph_revision(), initial_morph_input);
}

#[test]
fn geometry_revision_ignores_matrices_unused_by_the_mesh() {
    let mut renderer = renderer();
    renderer.set_skin_matrices(vec![Mat4::IDENTITY, Mat4::IDENTITY]);
    let initial = renderer.geometry_revision();

    renderer.set_skin_matrices(vec![
        Mat4::IDENTITY,
        Mat4::from_translation(Vec3::new(7.0, 0.0, 0.0)),
    ]);

    assert_eq!(renderer.geometry_revision(), initial);
    assert_eq!(
        renderer.skin_matrices()[1],
        Mat4::from_translation(Vec3::new(7.0, 0.0, 0.0))
    );

    renderer.set_skin_matrices(vec![
        Mat4::from_translation(Vec3::new(1.0, 0.0, 0.0)),
        renderer.skin_matrices()[1],
    ]);
    assert_ne!(renderer.geometry_revision(), initial);
}
