use super::super::tests::{morph_set, triangle_mesh};
use super::*;
use acacia_core::engine::EntityBits;

#[test]
fn position_only_meshes_regenerate_normals_and_every_tangent() {
    let params = surface_frame(&triangle_mesh(MeshVertexAttributes::Position)).expect("a surface frame pass");
    assert_eq!(
        params,
        SurfaceFrameParams {
            vertex_count: 3,
            vertex_words: VERTEX_WORDS,
            flags: FLAG_REGENERATE_NORMALS,
            generated_start: 0,
            triangle_offset: 0,
            padding: [0; 3],
        }
    );
}

#[test]
fn authored_normals_keep_theirs_and_generate_tangents_past_the_authored_ones() {
    let mut mesh = triangle_mesh(MeshVertexAttributes::PositionNormalUV);
    *acacia_mesh::engine::tangents_mut(&mut mesh) = vec![[1.0, 0.0, 0.0, 1.0]; 2];
    let params = surface_frame(&mesh).expect("one tangent to generate");
    assert_eq!(params.flags, 0);
    assert_eq!(params.generated_start, 2);
    assert_eq!(params.vertex_count, 3);
}

#[test]
fn a_mesh_authoring_its_whole_frame_needs_no_surface_frame_pass() {
    let mut mesh = triangle_mesh(MeshVertexAttributes::PositionNormal);
    *acacia_mesh::engine::tangents_mut(&mut mesh) = vec![[1.0, 0.0, 0.0, 1.0]; 3];
    assert!(surface_frame(&mesh).is_none());

    // Extra authored tangents cover every vertex too.
    acacia_mesh::engine::tangents_mut(&mut mesh).push([1.0, 0.0, 0.0, 1.0]);
    assert!(surface_frame(&mesh).is_none());
}

#[test]
fn position_only_meshes_regenerate_normals_even_with_authored_tangents() {
    let mut mesh = triangle_mesh(MeshVertexAttributes::Position);
    *acacia_mesh::engine::tangents_mut(&mut mesh) = vec![[1.0, 0.0, 0.0, 1.0]; 3];
    let params = surface_frame(&mesh).expect("normals to regenerate");
    assert_eq!(params.flags, FLAG_REGENERATE_NORMALS);
    assert_eq!(params.generated_start, 3);
}

#[test]
fn static_params_morph_without_skinning_or_history() {
    let targets = morph_set(5, vec![(vec![[0.0; 3]; 5], Vec::new()); 2]);
    assert_eq!(
        static_params(&targets, 4, 2),
        DeformationParams {
            vertex_count: 4,
            matrix_count: 0,
            matrix_offset: 0,
            vertex_words: VERTEX_WORDS,
            morph_offset: 0,
            morph_count: 2,
            morph_vertex_count: 5,
            flags: 0,
        }
    );
}

#[test]
fn static_morph_validation_and_entry_helpers_enforce_bounds() {
    let mesh = triangle_mesh(MeshVertexAttributes::Position);
    let targets = morph_set(
        3,
        vec![
            (vec![[0.1, 0.0, 0.0]; 3], Vec::new()),
            (vec![[0.0, 0.2, 0.0]; 3], Vec::new()),
        ],
    );
    assert!(valid_static_morph_inputs(
        &mesh,
        &targets,
        &[super::super::tests::weight(0, 0.5), super::super::tests::weight(1, 1.0)]
    ));
    assert!(!valid_static_morph_inputs(&mesh, &targets, &[]));
    assert!(!valid_static_morph_inputs(
        &mesh,
        &targets,
        &[super::super::tests::weight(0, 0.5); 3]
    ));
    assert!(!valid_static_morph_inputs(
        &mesh,
        &targets,
        &[super::super::tests::weight(0, f32::NAN)]
    ));
    let mut empty_mesh = mesh.clone();
    acacia_mesh::engine::positions_mut(&mut empty_mesh).clear();
    assert!(!valid_static_morph_inputs(
        &empty_mesh,
        &targets,
        &[super::super::tests::weight(0, 1.0)]
    ));
    let empty_targets = morph_set(0, vec![(Vec::new(), Vec::new())]);
    assert!(!valid_static_morph_inputs(
        &empty_mesh,
        &empty_targets,
        &[super::super::tests::weight(0, 1.0)]
    ));
    let wrong_verts = morph_set(2, vec![(vec![[0.0; 3]; 2], Vec::new())]);
    assert!(!valid_static_morph_inputs(
        &mesh,
        &wrong_verts,
        &[super::super::tests::weight(0, 1.0)]
    ));

    let base = GpuBufferId::PLACEHOLDER;
    let deltas = GpuBufferId::from_parts(1, 1).unwrap();
    let topo = GpuBufferId::from_parts(2, 1).unwrap();
    let base_params = surface_frame(&mesh).unwrap();
    assert_eq!(
        resolve_static_entry_buffers(Some(base), Some(deltas), None, None),
        Some(StaticEntryBuffers {
            base_vertices: base,
            morph_deltas: deltas,
            surface: None,
        })
    );
    assert_eq!(
        resolve_static_entry_buffers(Some(base), Some(deltas), Some(base_params), Some((topo, 17))),
        Some(StaticEntryBuffers {
            base_vertices: base,
            morph_deltas: deltas,
            surface: Some((topo, surface_frame_with_topology(base_params, 17))),
        })
    );
    assert!(resolve_static_entry_buffers(Some(base), Some(deltas), Some(base_params), None).is_none());
    assert!(resolve_static_entry_buffers(Some(base), Some(deltas), None, Some((topo, 17))).is_none());
    assert!(resolve_static_entry_buffers(None, Some(deltas), None, None).is_none());
    assert!(resolve_static_entry_buffers(Some(base), None, None, None).is_none());

    assert!(!needs_static_morph_recreate(3, 3, true, true));
    assert!(needs_static_morph_recreate(2, 3, true, true));
    assert!(needs_static_morph_recreate(3, 3, false, true));
    assert!(needs_static_morph_recreate(3, 3, true, false));

    let expected_bytes = acacia_mesh::engine::interleaved_vertex_data(&mesh);
    assert_eq!(
        static_base_vertex_bytes(&mesh, expected_bytes.len() as u64),
        Some(expected_bytes.clone())
    );
    assert!(static_base_vertex_bytes(&mesh, expected_bytes.len() as u64 - 1).is_none());

    let base_params = surface_frame(&mesh).unwrap();
    let with_topo = surface_frame_with_topology(base_params, 17);
    assert_eq!(with_topo.triangle_offset, 17);
    assert_eq!(with_topo.flags, base_params.flags);

    assert_eq!(static_morph_output_bytes(3), 3 * SURFACE_VERTEX_STRIDE);
    assert_eq!(pack_static_weight_words(0, &[]), [0]);
    assert_eq!(
        pack_static_weight_words(3, &[super::super::tests::weight(1, 0.5)]),
        [1, 0.5f32.to_bits(), 0, 0, 0, 0]
    );
}

#[test]
fn static_weight_update_plan_skips_unchanged_and_updates_params_on_count_change() {
    let targets = morph_set(
        3,
        vec![
            (vec![[0.1, 0.0, 0.0]; 3], Vec::new()),
            (vec![[0.0, 0.2, 0.0]; 3], Vec::new()),
        ],
    );
    let w0 = [super::super::tests::weight(0, 0.5)];
    let w1 = [super::super::tests::weight(0, 0.75)];
    let w2 = [
        super::super::tests::weight(0, 0.75),
        super::super::tests::weight(1, 0.25),
    ];

    assert!(plan_static_weight_update(&w0, &w0, &targets, 3).is_none());
    let same_len = plan_static_weight_update(&w0, &w1, &targets, 3).unwrap();
    assert_eq!(same_len.weight_words, pack_weights(&w1));
    assert!(same_len.params.is_none());

    let diff_len = plan_static_weight_update(&w1, &w2, &targets, 3).unwrap();
    assert_eq!(diff_len.weight_words, pack_weights(&w2));
    assert_eq!(diff_len.params, Some(static_params(&targets, 3, 2)));

    let mut stored = w1.to_vec();
    let mut buffers = BufferStore::new();
    let mut uploads = FrameUploadBatch::new();
    assert!(
        apply_static_weight_update(
            GpuBufferId::PLACEHOLDER,
            GpuBufferId::PLACEHOLDER,
            &mut stored,
            &diff_len,
            &w2,
            &buffers,
            &mut uploads,
        )
        .is_err()
    );
    assert_eq!(stored, w1);

    let params_only = StaticWeightUpdatePlan {
        weight_words: Vec::new(),
        params: diff_len.params,
    };
    assert!(
        apply_static_weight_update(
            GpuBufferId::PLACEHOLDER,
            GpuBufferId::PLACEHOLDER,
            &mut stored,
            &params_only,
            &w2,
            &buffers,
            &mut uploads,
        )
        .is_err()
    );

    let noop = StaticWeightUpdatePlan {
        weight_words: Vec::new(),
        params: None,
    };
    assert!(
        apply_static_weight_update(
            GpuBufferId::PLACEHOLDER,
            GpuBufferId::PLACEHOLDER,
            &mut stored,
            &noop,
            &w2,
            &buffers,
            &mut uploads,
        )
        .is_ok()
    );
    assert_eq!(stored, w2);

    let mut store = SkinnedMeshGpuStore::new();
    let entity = Entity::new(11, 1);
    let mesh = triangle_mesh(MeshVertexAttributes::Position);
    let targets = morph_set(3, vec![(vec![[0.0; 3]; 3], Vec::new())]);
    assert!(
        store
            .accept_static_morph_inputs(
                entity,
                &mesh,
                &targets,
                &[MorphWeight { target: 0, weight: 1.0 }],
                &mut buffers,
            )
            .is_some()
    );
    assert!(
        store
            .accept_static_morph_inputs(entity, &mesh, &targets, &[], &mut buffers)
            .is_none()
    );
    assert_eq!(store.static_morph(entity), None);
    assert_eq!(store.remove_static_morph(entity, &mut buffers), None);
    assert_eq!(store.retain_static_morphs(&mut buffers, |_, _| false), 0);
}
