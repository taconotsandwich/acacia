use super::*;
use acacia_core::engine::ToScript;
use acacia_core::{Aabb3D, SkinInfluence, Vector3};
use acacia_mesh::{Mesh, MeshVertexAttributes, SURFACE_VERTEX_STRIDE};
use glam::{Mat4, Vec3};

mod bounds;

type TargetDeltas = (Vec<[f32; 3]>, Vec<[f32; 3]>);

/// Morph targets as plain position and normal delta lists.
struct TestTargets {
    vertex_count: u32,
    targets: Vec<TargetDeltas>,
}

impl MorphTargetSource for TestTargets {
    fn vertex_count(&self) -> u32 {
        self.vertex_count
    }

    fn target_count(&self) -> usize {
        self.targets.len()
    }

    fn target(&self, index: usize) -> MorphTargetDeltas<'_> {
        let (positions, normals) = &self.targets[index];
        MorphTargetDeltas { positions, normals }
    }
}

pub(super) fn morph_set(vertex_count: u32, targets: Vec<TargetDeltas>) -> Arc<MorphTargetSet> {
    Arc::new(MorphTargetSet::new(Arc::new(TestTargets { vertex_count, targets })))
}

pub(super) fn weight(target: u32, weight: f32) -> MorphWeight {
    MorphWeight { target, weight }
}

/// `vertex_count` vertices that each follow joint 0 alone.
pub(super) fn rigid_influences(vertex_count: usize) -> SkinInfluences {
    SkinInfluences::new(
        vec![1; vertex_count],
        vec![SkinInfluence { joint: 0, weight: 1.0 }; vertex_count],
    )
    .expect("one full influence per vertex")
}

fn read_f32(bytes: &[u8], offset: usize) -> f32 {
    f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn renderer() -> SkinnedMeshRenderer {
    let mut renderer = SkinnedMeshRenderer::default();
    renderer.set_skinning(
        vec![Mat4::from_translation(Vec3::new(2.0, 0.0, 0.0)).to_script()],
        rigid_influences(2),
    );
    renderer
}

#[test]
fn component_name_matches_public_api() {
    assert_eq!(SkinnedMeshRenderer::name(), "SkinnedMeshRenderer");
}

pub(super) fn triangle_mesh(vertex_format: MeshVertexAttributes) -> Mesh {
    let has_normals = !matches!(vertex_format, MeshVertexAttributes::Position);
    let has_uvs = matches!(vertex_format, MeshVertexAttributes::PositionNormalUV);
    let uvs = if has_uvs {
        vec![[0.0, 0.0], [1.0, 0.0], [0.0, 1.0]]
    } else {
        Vec::new()
    };
    acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
        normals: if has_normals {
            vec![[0.0, 1.0, 0.0]; 3]
        } else {
            Vec::new()
        },
        uvs: uvs.clone(),
        uv_sets: if has_uvs { vec![uvs] } else { Vec::new() },
        indices: vec![0, 1, 2],
        bounds: Aabb3D::new(Vector3::ZERO, Vector3::new(1.0, 0.0, 1.0)),
        vertex_format,
        ..Default::default()
    })
}

fn triangle_renderer() -> SkinnedMeshRenderer {
    let mut renderer = SkinnedMeshRenderer::default();
    renderer.set_skinning(
        vec![Mat4::from_translation(Vec3::new(2.0, 0.0, 0.0)).to_script()],
        rigid_influences(3),
    );
    renderer
}

/// GPU deformation reads the mesh's canonical bind-pose stream, so every
/// authored vertex format must provide the same output stride.
#[test]
fn every_vertex_format_builds_canonical_surface_vertex_bytes() {
    let stride = SURFACE_VERTEX_STRIDE as usize;
    for vertex_format in [
        MeshVertexAttributes::Position,
        MeshVertexAttributes::PositionNormal,
        MeshVertexAttributes::PositionNormalUV,
    ] {
        let mesh = triangle_mesh(vertex_format);
        let renderer = triangle_renderer();
        let bytes = acacia_mesh::engine::interleaved_vertex_data(&mesh);

        assert_eq!(
            bytes.len(),
            mesh.vertex_count() * stride,
            "{vertex_format:?} skinned bytes must match the canonical stride"
        );
        assert!(inputs::valid_deformation_inputs(&mesh, &mesh, &renderer, None));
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
    let mesh = triangle_mesh(MeshVertexAttributes::Position);
    let bytes = acacia_mesh::engine::interleaved_vertex_data(&mesh);

    for index in 0..mesh.vertex_count() {
        let normal = index * stride + 12;
        assert_eq!(read_f32(&bytes, normal), 0.0);
        assert!((read_f32(&bytes, normal + 4).abs() - 1.0).abs() < 1e-6);
        assert_eq!(read_f32(&bytes, normal + 8), 0.0);
    }
}

#[test]
fn geometry_revision_changes_only_when_render_inputs_change() {
    let mut renderer = renderer();
    let initial = renderer.geometry_revision_internal();
    let initial_matrix_input = renderer.skin_matrices_revision();
    let initial_influence_input = renderer.influences_revision();
    let initial_morph_input = renderer.morph_revision_internal();
    let matrices = renderer.skin_matrices().to_vec();
    let influences = renderer.influences().clone();

    renderer.set_skinning(matrices.clone(), influences.clone());
    assert_eq!(renderer.geometry_revision_internal(), initial);
    assert_eq!(renderer.skin_matrices_revision(), initial_matrix_input);
    assert_eq!(renderer.influences_revision(), initial_influence_input);

    renderer.set_skin_matrices(vec![Matrix4x4::IDENTITY]);
    let after_skinning = renderer.geometry_revision_internal();
    assert_ne!(after_skinning, initial);
    assert_ne!(renderer.skin_matrices_revision(), initial_matrix_input);

    renderer.set_skin_matrices(vec![Matrix4x4::IDENTITY]);
    renderer.set_skin_influences(influences);
    assert_eq!(renderer.geometry_revision_internal(), after_skinning);

    let targets = morph_set(2, vec![(vec![[0.1, 0.0, 0.0]; 2], Vec::new())]);
    renderer.set_morphs_internal(Arc::clone(&targets), vec![weight(0, 1.0)]);
    let after_morph = renderer.geometry_revision_internal();
    let morph_input = renderer.morph_revision_internal();
    assert_ne!(after_morph, after_skinning);
    assert_ne!(morph_input, initial_morph_input);

    renderer.set_morphs_internal(Arc::clone(&targets), vec![weight(0, 1.0)]);
    assert_eq!(renderer.geometry_revision_internal(), after_morph);
    assert_eq!(renderer.morph_revision_internal(), morph_input);

    renderer.set_morphs_internal(targets, Vec::new());
    assert!(renderer.morph_targets_internal().is_none());
    assert!(renderer.morph_weights_internal().is_empty());
    assert_ne!(renderer.geometry_revision_internal(), after_morph);
    assert_ne!(renderer.morph_revision_internal(), morph_input);
}

#[test]
fn geometry_revision_ignores_matrices_unused_by_the_mesh() {
    let mut renderer = renderer();
    renderer.set_skin_matrices(vec![Matrix4x4::IDENTITY, Matrix4x4::IDENTITY]);
    let initial = renderer.geometry_revision_internal();

    renderer.set_skin_matrices(vec![
        Matrix4x4::IDENTITY,
        Mat4::from_translation(Vec3::new(7.0, 0.0, 0.0)).to_script(),
    ]);

    assert_eq!(renderer.geometry_revision_internal(), initial);
    assert_eq!(
        renderer.skin_matrices()[1],
        Mat4::from_translation(Vec3::new(7.0, 0.0, 0.0)).to_script()
    );

    renderer.set_skin_matrices(vec![
        Mat4::from_translation(Vec3::new(1.0, 0.0, 0.0)).to_script(),
        renderer.skin_matrices()[1],
    ]);
    assert_ne!(renderer.geometry_revision_internal(), initial);
}

#[test]
fn geometry_revision_follows_every_weighted_joint_of_a_vertex() {
    let mut renderer = SkinnedMeshRenderer::default();
    let list = (0..6_u16)
        .map(|joint| SkinInfluence {
            joint,
            weight: if joint == 3 { 0.0 } else { 1.0 },
        })
        .collect();
    renderer.set_skinning(
        vec![Matrix4x4::IDENTITY; 6],
        SkinInfluences::new(vec![6], list).expect("six influences"),
    );
    let moved = |joint: usize| {
        let mut matrices = vec![Mat4::IDENTITY; 6];
        matrices[joint] = Mat4::from_translation(Vec3::X);
        matrices
    };

    let initial = renderer.geometry_revision_internal();
    renderer.set_skin_matrices(moved(3).to_script());
    assert_eq!(renderer.geometry_revision_internal(), initial, "joint 3 has no weight");
    renderer.set_skin_matrices(moved(5).to_script());
    assert_ne!(
        renderer.geometry_revision_internal(),
        initial,
        "the sixth joint moves the vertex"
    );

    renderer.clear_skinning();
    assert_eq!(renderer.influences().vertex_count(), 0);
    let cleared = renderer.geometry_revision_internal();
    renderer.clear_skinning();
    assert_eq!(renderer.geometry_revision_internal(), cleared);
}

#[test]
fn set_morphs_updates_revision_when_either_targets_or_weights_change() {
    let mut renderer = SkinnedMeshRenderer::default();
    let targets_a = morph_set(3, vec![(vec![[0.5, 0.0, 0.0]; 3], Vec::new())]);
    let targets_b = morph_set(3, vec![(vec![[0.5, 0.0, 0.0]; 3], Vec::new())]);
    let weights_a = vec![weight(0, 0.5)];
    let weights_b = vec![weight(0, 0.75)];

    renderer.set_morphs_internal(Arc::clone(&targets_a), weights_a.clone());
    let rev1 = renderer.geometry_revision_internal();

    renderer.set_morphs_internal(Arc::clone(&targets_a), weights_a.clone());
    assert_eq!(renderer.geometry_revision_internal(), rev1);

    // Same weights, different target set must still update and advance revisions.
    renderer.set_morphs_internal(Arc::clone(&targets_b), weights_a);
    let rev2 = renderer.geometry_revision_internal();
    assert_ne!(rev2, rev1);
    assert!(Arc::ptr_eq(renderer.morph_targets_internal().unwrap(), &targets_b));

    // Same target set, different weights must still update and advance revisions.
    renderer.set_morphs_internal(targets_b, weights_b.clone());
    assert_ne!(renderer.geometry_revision_internal(), rev2);
    assert_eq!(renderer.morph_weights_internal(), weights_b.as_slice());
}
