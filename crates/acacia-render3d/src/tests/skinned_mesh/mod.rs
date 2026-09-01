use super::*;
use std::sync::Arc;

use acacia_core::Entity;
use acacia_gpu::BufferHandle;
use acacia_mesh::{BoundingBox, SURFACE_VERTEX_STRIDE};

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
    renderer.set_morph_deltas(
        vec![[0.25, 0.0, 0.0], [0.0, 0.5, 0.0]],
        vec![[0.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
    );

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
    renderer.set_skin_matrices(vec![Mat4::from_rotation_z(std::f32::consts::FRAC_PI_2)]);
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
    renderer.set_influences(renderer.influences()[..1].to_vec());
    assert!(renderer.build_vertex_bytes(&test_mesh()).is_none());
}

#[test]
fn rejects_zero_weight_vertices() {
    let mut renderer = renderer();
    renderer.set_influences(vec![SkinInfluence::default(); 2]);
    assert!(renderer.build_vertex_bytes(&test_mesh()).is_none());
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

/// The skinned bytes replace the mesh's own vertex buffer while the draw keeps
/// the pipeline layout built from `Mesh::vertex_buffer_layout`, so a mesh
/// without UVs or normals must still produce full-stride surface vertices.
#[test]
fn every_vertex_format_builds_canonical_surface_vertex_bytes() {
    let stride = SURFACE_VERTEX_STRIDE as usize;
    for vertex_format in [
        VertexFormat::Position,
        VertexFormat::PositionNormal,
        VertexFormat::PositionNormalUv,
    ] {
        let mesh = triangle_mesh(vertex_format);
        let bytes = triangle_renderer().build_vertex_bytes(&mesh).unwrap();

        assert_eq!(
            bytes.len(),
            mesh.positions.len() * stride,
            "{vertex_format:?} skinned bytes must match the canonical stride"
        );
        assert_eq!(bytes.len(), mesh.interleaved_vertex_data().len());
        assert_eq!(read_f32(&bytes, 0), 2.0);
        assert_eq!(read_f32(&bytes, stride), 3.0);
        assert_eq!(read_f32(&bytes, 2 * stride), 2.0);
        assert_eq!(read_f32(&bytes, 2 * stride + 8), 1.0);
    }
}

/// A position-only mesh has no authored normals, so they are regenerated from
/// the deformed positions rather than left at zero.
#[test]
fn position_only_meshes_take_normals_from_the_skinned_geometry() {
    let stride = SURFACE_VERTEX_STRIDE as usize;
    let mesh = triangle_mesh(VertexFormat::Position);
    let bytes = triangle_renderer().build_vertex_bytes(&mesh).unwrap();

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

#[test]
fn gpu_store_reuses_only_matching_mesh_revision() {
    let entity = Entity::new(7, 1);
    let handle = BufferHandle::PLACEHOLDER;
    let mesh = Arc::new(test_mesh());
    let mut store = SkinnedMeshGpuStore::new();
    store.buffers.insert(
        entity,
        gpu::SkinnedMeshGpuBuffer {
            output: handle,
            output_capacity: 128,
            deformation_inputs: handle,
            deformation_capacity: 256,
            base_vertices: handle,
            layout: gpu::DeformationInputLayout::new(2, 1),
            vertex_count: 2,
            matrix_count: 1,
            mesh: Arc::clone(&mesh),
            geometry_revision: 4,
            skin_matrices_revision: 1,
            influences_revision: 1,
            morph_revision: 0,
        },
    );

    assert_eq!(store.get_current(entity, &mesh, 4), Some(handle));
    assert_eq!(store.get_current(entity, &mesh, 5), None);

    let reloaded_mesh = Arc::new(test_mesh());
    assert_eq!(store.get_current(entity, &reloaded_mesh, 4), None);
}
