use super::super::tests::{morph_set, triangle_mesh, weight};
use super::*;
use acacia_core::SkinInfluence;
use acacia_mesh::MeshVertexAttributes;
use glam::Vec3;

fn test_renderer() -> SkinnedMeshRenderer {
    let mut renderer = SkinnedMeshRenderer::default();
    renderer.set_skinning(
        vec![glam::Mat4::from_translation(Vec3::new(2.0, 0.0, 0.0))],
        vec![acacia_core::engine::skin_influence_from_arrays([0, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]); 3],
    );
    renderer
}

fn two_targets() -> Arc<MorphTargetSet> {
    morph_set(
        3,
        vec![
            (vec![[0.25, 0.0, 0.0]; 3], Vec::new()),
            (vec![[0.0, 0.5, 0.0]; 3], vec![[0.0, 0.0, 1.0]; 3]),
        ],
    )
}

#[test]
fn packed_layout_is_tightly_partitioned() {
    let layout = DeformationInputLayout::new(2, 4, 3);
    assert_eq!(layout.influence_words, 0);
    assert_eq!(layout.morph_words, 12);
    assert_eq!(layout.matrix_words, 20);
    assert_eq!(layout.total_words, 68);

    let unskinned = DeformationInputLayout::new(0, 2, 0);
    assert_eq!(unskinned.morph_words, 0);
    assert_eq!(unskinned.total_words, 4);
    assert_eq!(DeformationInputLayout::new(0, 0, 0).total_words, 1);
}

#[test]
fn influence_packing_preserves_joint_and_weight_bits() {
    let influence = acacia_core::engine::skin_influence_from_arrays([1, 2, 65_534, 65_535], [0.1, 0.2, 0.3, 0.4]);
    let words = pack_influences(&[influence]);
    assert_eq!(words[0], 1 | (2 << 16));
    assert_eq!(words[1], 65_534 | (65_535 << 16));
    assert_eq!(
        &words[2..],
        &acacia_core::engine::skin_influence_weights(&influence).map(f32::to_bits)
    );
}

#[test]
fn weight_packing_preserves_target_and_weight_bits() {
    let words = pack_weights(&[weight(1, 0.25), weight(4, -0.5)]);
    assert_eq!(words, [1, 0.25f32.to_bits(), 4, (-0.5f32).to_bits()]);
}

#[test]
fn packed_inputs_preserve_weights_and_column_major_skin_matrices() {
    let mut renderer = test_renderer();
    renderer.set_morphs_internal(two_targets(), vec![weight(1, 0.75)]);
    let layout = renderer_layout(&renderer, 3);
    let words = pack_deformation_inputs(&renderer, layout);

    assert_eq!(words.len(), layout.total_words);
    assert_eq!(words[layout.morph_words], 1);
    assert_eq!(words[layout.morph_words + 1], 0.75f32.to_bits());
    assert_eq!(&words[layout.morph_words + 2..layout.matrix_words], &[0, 0]);
    assert_eq!(words[layout.matrix_words + 12], 2.0f32.to_bits());
    assert_eq!(words[layout.matrix_words + 15], 1.0f32.to_bits());
}

#[test]
fn deformation_params_match_packed_word_offsets() {
    let mut renderer = test_renderer();
    renderer.set_morphs_internal(two_targets(), vec![weight(0, 1.0), weight(1, 0.5)]);
    let layout = renderer_layout(&renderer, 3);
    let params = deformation_params(3, &renderer, layout);
    assert_eq!(size_of::<DeformationParams>(), 32);
    assert_eq!(params.vertex_count, 3);
    assert_eq!(params.vertex_words as u64 * 4, SURFACE_VERTEX_STRIDE);
    assert_eq!(params.matrix_count, 1);
    assert_eq!(params.matrix_offset, layout.matrix_words as u32);
    assert_eq!(params.morph_offset, layout.morph_words as u32);
    assert_eq!(params.morph_count, 2);
    assert_eq!(params.morph_vertex_count, 3);
    assert_eq!(params.flags, FLAG_HISTORY | FLAG_SKINNED);

    renderer.clear_skinning();
    let layout = renderer_layout(&renderer, 3);
    let params = deformation_params(3, &renderer, layout);
    assert_eq!(layout.morph_words, 0);
    assert_eq!(params.flags, FLAG_HISTORY);
}

#[test]
fn deformation_validation_rejects_mismatched_or_invalid_inputs() {
    let mesh = triangle_mesh(MeshVertexAttributes::PositionNormalUV);
    let mut renderer = test_renderer();
    assert!(valid_deformation_inputs(&mesh, &renderer));

    renderer.set_skin_influences(vec![SkinInfluence::default(); 3]);
    assert!(!valid_deformation_inputs(&mesh, &renderer));

    let mut renderer = test_renderer();
    renderer.set_skin_influences(renderer.influences()[..2].to_vec());
    assert!(!valid_deformation_inputs(&mesh, &renderer));

    let mut renderer = test_renderer();
    renderer.set_skin_matrices(vec![glam::Mat4::from_cols_array(&[f32::NAN; 16])]);
    assert!(!valid_deformation_inputs(&mesh, &renderer));

    let mut renderer = test_renderer();
    renderer.set_morphs_internal(
        morph_set(3, vec![(vec![[f32::INFINITY, 0.0, 0.0]; 3], Vec::new())]),
        vec![weight(0, 1.0)],
    );
    assert!(!valid_deformation_inputs(&mesh, &renderer));

    let mut renderer = test_renderer();
    renderer.set_morphs_internal(two_targets(), vec![weight(0, 1.0); 3]);
    assert!(!valid_deformation_inputs(&mesh, &renderer));
}

#[test]
fn unskinned_renderers_deform_with_skinning_off() {
    let mesh = triangle_mesh(MeshVertexAttributes::PositionNormal);
    let mut renderer = SkinnedMeshRenderer::default();
    assert!(valid_deformation_inputs(&mesh, &renderer));
    renderer.set_morphs_internal(two_targets(), vec![weight(1, 0.5)]);
    assert!(valid_deformation_inputs(&mesh, &renderer));

    renderer.set_skin_matrices(vec![glam::Mat4::IDENTITY]);
    assert!(
        !valid_deformation_inputs(&mesh, &renderer),
        "matrices without influences are a broken skin, not an unskinned mesh"
    );
}

#[test]
fn entries_keep_their_buffers_only_for_the_same_target_set() {
    let targets = two_targets();
    assert!(same_targets(None, None));
    assert!(same_targets(Some(&targets), Some(&Arc::clone(&targets))));
    assert!(!same_targets(Some(&targets), Some(&two_targets())));
    assert!(!same_targets(Some(&targets), None));
    assert!(!same_targets(None, Some(&targets)));
}

#[test]
fn layout_bytes_and_input_validation_boundaries() {
    let layout = DeformationInputLayout::new(2, 4, 3);
    assert_eq!(layout.total_bytes(), layout.total_words * std::mem::size_of::<u32>());

    let mesh = triangle_mesh(MeshVertexAttributes::PositionNormal);
    let mut renderer = test_renderer();
    let targets = two_targets();
    renderer.set_morphs_internal(Arc::clone(&targets), vec![weight(0, 0.25), weight(1, 0.75)]);
    assert!(valid_deformation_inputs(&mesh, &renderer));

    // Zero-weight influence slots may carry an out-of-range joint index safely.
    renderer.set_skinning(
        vec![glam::Mat4::IDENTITY],
        vec![acacia_core::engine::skin_influence_from_arrays([0, 99, 99, 99], [1.0, 0.0, 0.0, 0.0]); 3],
    );
    assert!(valid_deformation_inputs(&mesh, &renderer));

    // Total influence weight must be strictly greater than f32::EPSILON.
    renderer.set_skinning(
        vec![glam::Mat4::IDENTITY],
        vec![acacia_core::engine::skin_influence_from_arrays([0, 0, 0, 0], [f32::EPSILON, 0.0, 0.0, 0.0]); 3],
    );
    assert!(!valid_deformation_inputs(&mesh, &renderer));
}

#[test]
fn queue_words_skips_empty_slices_and_checks_handles_for_nonempty_slices() {
    let mut uploads = FrameUploadBatch::new();
    let buffers = BufferStore::new();
    assert!(queue_words(&mut uploads, &buffers, GpuBufferId::PLACEHOLDER, 0, &[]).is_ok());
    assert!(queue_words(&mut uploads, &buffers, GpuBufferId::PLACEHOLDER, 0, &[1]).is_err());
    assert_eq!(super::super::inputs::word_byte_offset(3), 12);
}

#[test]
fn deform_buffer_usages_include_every_required_flag() {
    assert_eq!(
        deform_output_usages(),
        BufferUsages::VERTEX | BufferUsages::STORAGE | BufferUsages::COPY_SRC
    );
    assert_eq!(deform_input_usages(), BufferUsages::STORAGE | BufferUsages::COPY_DST);
    assert_eq!(deform_params_usages(), BufferUsages::UNIFORM | BufferUsages::COPY_DST);
    assert_eq!(skinned_previous_usages(), BufferUsages::VERTEX | BufferUsages::STORAGE);
}

#[test]
fn pending_dispatches_deduplicate_per_batch_and_drop_by_owner() {
    let mut pending = PendingDispatches::<u32>::default();
    assert!(pending.take_batch().is_none());

    let e1 = Entity::new(1, 1);
    let e2 = Entity::new(2, 1);
    let mut q1 = None;
    let mut q2 = None;

    pending.queue(DispatchOwner::Skinned(e1), &mut q1, Some(10), None);
    pending.queue(DispatchOwner::Skinned(e1), &mut q1, Some(99), None);
    pending.queue(DispatchOwner::PositionStream(e2), &mut q2, None, Some(20));
    let (deform, surface) = pending.take_batch().unwrap();
    assert_eq!(deform, [10]);
    assert_eq!(surface, [20]);
    assert!(pending.take_batch().is_none());

    pending.queue(DispatchOwner::StaticMorph(e1), &mut q1, Some(30), Some(40));
    pending.queue(DispatchOwner::PositionStream(e2), &mut q2, None, Some(50));
    pending.drop_owner(DispatchOwner::StaticMorph(e1));
    let (deform, surface) = pending.take_batch().unwrap();
    assert!(deform.is_empty());
    assert_eq!(surface, [50]);
}

#[test]
fn skinned_store_decisions_judge_recreate_rebind_staleness_and_limits() {
    assert_eq!(skinned_output_bytes(3), Some(3 * SURFACE_VERTEX_STRIDE as usize));
    assert_eq!(skinned_output_bytes(usize::MAX), None);

    assert!(has_consecutive_frame_history(0, 1));
    assert!(!has_consecutive_frame_history(1, 1));
    assert!(has_consecutive_frame_history(u64::MAX, 0));

    let live_entity = Entity::new(1, 1);
    let stale_entity = Entity::new(2, 1);
    let live = HashSet::from([live_entity]);
    assert!(!is_stale_skinned_entry(live_entity, 0, 5, &live));
    assert!(!is_stale_skinned_entry(stale_entity, 4, 5, &live));
    assert!(is_stale_skinned_entry(stale_entity, 3, 5, &live));

    assert!(matches_current_skinned_entry(7, 7, true));
    assert!(!matches_current_skinned_entry(6, 7, true));
    assert!(!matches_current_skinned_entry(7, 7, false));

    let base = GpuBufferId::PLACEHOLDER;
    let other_base = GpuBufferId::from_parts(1, 1).unwrap();
    assert!(!needs_skinned_recreate(128, 128, base, base, 2, 2, true));
    assert!(needs_skinned_recreate(127, 128, base, base, 2, 2, true));
    assert!(needs_skinned_recreate(128, 128, base, other_base, 2, 2, true));
    assert!(needs_skinned_recreate(128, 128, base, base, 1, 2, true));
    assert!(needs_skinned_recreate(128, 128, base, base, 2, 2, false));

    let layout = DeformationInputLayout::new(3, 2, 1);
    assert!(!needs_skinned_rebind(layout.total_bytes(), layout, layout, true));
    assert!(needs_skinned_rebind(layout.total_bytes() - 1, layout, layout, true));
    assert!(needs_skinned_rebind(
        layout.total_bytes(),
        DeformationInputLayout::new(2, 2, 1),
        layout,
        true
    ));
    assert!(needs_skinned_rebind(
        layout.total_bytes(),
        DeformationInputLayout::new(3, 1, 1),
        layout,
        true
    ));
    assert!(needs_skinned_rebind(layout.total_bytes(), layout, layout, false));

    let empty = morph_set(0, Vec::new());
    assert!(morph_delta_upload_words(&empty, u64::MAX).is_none());
    let targets = two_targets();
    let expected_words = targets.delta_words().unwrap();
    let exact_bytes = (expected_words.len() * size_of::<u32>()) as u64;
    assert_eq!(morph_delta_upload_words(&targets, exact_bytes), Some(expected_words));
    assert!(morph_delta_upload_words(&targets, exact_bytes - 1).is_none());

    let mesh = triangle_mesh(MeshVertexAttributes::Position);
    let topo = MeshTopology::new(&mesh).unwrap();
    let topo_bytes = (topo.words.len() * size_of::<u32>()) as u64;
    assert!(mesh_topology_within_limit(&mesh, topo_bytes).is_some());
    assert!(mesh_topology_within_limit(&mesh, topo_bytes - 1).is_none());

    let e3 = Entity::new(3, 1);
    let dropped = collect_unkept_entities(
        [(live_entity, base), (stale_entity, base), (e3, base)].into_iter(),
        |entity, _| entity == live_entity,
    );
    assert_eq!(dropped, [stale_entity, e3]);
}

#[test]
fn skinned_update_plan_detects_each_changed_input_independently() {
    let mut renderer = test_renderer();
    let targets = two_targets();
    renderer.set_morphs_internal(Arc::clone(&targets), vec![weight(0, 0.5)]);
    let layout = renderer_layout(&renderer, 3);
    let params = deformation_params(3, &renderer, layout);

    let idle = plan_skinned_update(
        renderer.influences_revision(),
        renderer.morph_revision_internal(),
        renderer.skin_matrices_revision(),
        params,
        3,
        &renderer,
        layout,
    );
    assert!(!idle.upload_influences);
    assert!(!idle.upload_morph_weights);
    assert!(!idle.upload_skin_matrices);
    assert!(!idle.upload_params);

    renderer.set_skin_matrices(vec![glam::Mat4::IDENTITY]);
    let mat_only = plan_skinned_update(
        renderer.influences_revision(),
        renderer.morph_revision_internal(),
        renderer.skin_matrices_revision() - 1,
        params,
        3,
        &renderer,
        layout,
    );
    assert!(!mat_only.upload_influences);
    assert!(!mat_only.upload_morph_weights);
    assert!(mat_only.upload_skin_matrices);
    assert!(!mat_only.upload_params);

    renderer.set_morphs_internal(targets, vec![weight(0, 0.25), weight(1, 0.75)]);
    let morph_and_params = plan_skinned_update(
        renderer.influences_revision() - 1,
        renderer.morph_revision_internal() - 1,
        renderer.skin_matrices_revision(),
        params,
        3,
        &renderer,
        layout,
    );
    assert!(morph_and_params.upload_influences);
    assert!(morph_and_params.upload_morph_weights);
    assert!(!morph_and_params.upload_skin_matrices);
    assert!(morph_and_params.upload_params);
}

#[test]
fn skinned_input_state_and_empty_store_preserve_revisions_on_missing_buffers() {
    let mut renderer = test_renderer();
    let targets = two_targets();
    renderer.set_morphs_internal(Arc::clone(&targets), vec![weight(0, 0.5)]);
    let layout = renderer_layout(&renderer, 3);
    let params = deformation_params(3, &renderer, layout);
    let mut state = SkinnedInputState::new(
        GpuBufferId::PLACEHOLDER,
        GpuBufferId::PLACEHOLDER,
        params,
        layout,
        &renderer,
    );
    let mut buffers = BufferStore::new();
    let mut uploads = FrameUploadBatch::new();

    assert!(update_skinned_input_state(&mut state, 3, &renderer, &buffers, &mut uploads).is_ok());
    assert_eq!(state.geometry_revision, renderer.geometry_revision_internal());

    renderer.set_skin_matrices(vec![glam::Mat4::IDENTITY]);
    assert!(update_skinned_input_state(&mut state, 3, &renderer, &buffers, &mut uploads).is_err());
    assert_ne!(state.skin_matrices_revision, renderer.skin_matrices_revision());

    let mut influence_state = SkinnedInputState::new(
        GpuBufferId::PLACEHOLDER,
        GpuBufferId::PLACEHOLDER,
        params,
        layout,
        &renderer,
    );
    renderer.set_skin_influences(vec![
        acacia_core::engine::skin_influence_from_arrays(
            [0, 0, 0, 0],
            [0.5, 0.5, 0.0, 0.0]
        );
        3
    ]);
    assert!(update_skinned_input_state(&mut influence_state, 3, &renderer, &buffers, &mut uploads).is_err());
    assert_ne!(influence_state.influences_revision, renderer.influences_revision());

    let mut morph_state = SkinnedInputState::new(
        GpuBufferId::PLACEHOLDER,
        GpuBufferId::PLACEHOLDER,
        params,
        layout,
        &renderer,
    );
    renderer.set_morphs_internal(targets, vec![weight(0, 0.25)]);
    assert!(update_skinned_input_state(&mut morph_state, 3, &renderer, &buffers, &mut uploads).is_err());
    assert_ne!(morph_state.morph_revision, renderer.morph_revision_internal());

    let mut params_state = SkinnedInputState::new(
        GpuBufferId::PLACEHOLDER,
        GpuBufferId::PLACEHOLDER,
        DeformationParams {
            morph_count: 99,
            ..deformation_params(3, &renderer, layout)
        },
        layout,
        &renderer,
    );
    assert!(update_skinned_input_state(&mut params_state, 3, &renderer, &buffers, &mut uploads).is_err());
    assert_eq!(params_state.params_value.morph_count, 99);

    let mut store = SkinnedMeshGpuStore::new();
    let entity = Entity::new(9, 1);
    let mesh = Arc::new(triangle_mesh(MeshVertexAttributes::PositionNormal));
    store.begin_frame();
    assert_eq!(store.frame, 1);
    store.begin_frame();
    assert_eq!(store.frame, 2);
    assert!(store.is_empty());
    assert_eq!(store.len(), 0);
    assert_eq!(store.previous_vertices(entity), None);
    assert_eq!(store.get(entity), None);
    assert_eq!(store.get_current(entity, &mesh, 0), None);
    assert!(!store.remove(entity, &mut buffers));
    assert_eq!(store.cleanup_stale(&HashSet::from([entity]), &mut buffers), 0);
    assert!(store.take_dispatch_batch().is_none());
}
