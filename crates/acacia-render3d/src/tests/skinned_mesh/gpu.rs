use super::super::tests::{morph_set, rigid_influences, triangle_mesh, weight};
use super::*;
use acacia_core::engine::EntityBits;
use acacia_core::engine::ToScript;
use acacia_core::{Matrix4x4, SkinInfluence, SkinInfluences};
use acacia_mesh::MeshVertexAttributes;
use glam::Vec3;

fn test_renderer() -> SkinnedMeshRenderer {
    let mut renderer = SkinnedMeshRenderer::default();
    renderer.set_skinning(
        vec![glam::Mat4::from_translation(Vec3::new(2.0, 0.0, 0.0)).to_script()],
        rigid_influences(3),
    );
    renderer
}

fn influence(joint: u16, weight: f32) -> SkinInfluence {
    SkinInfluence::new(joint, weight)
}

/// Influences with `counts[v]` of `list` on vertex `v`.
fn influences(counts: Vec<u8>, list: Vec<SkinInfluence>) -> SkinInfluences {
    SkinInfluences::new(counts, list).expect("valid influences")
}

/// The renderer's inputs as the base mesh's `vertex_count` vertices read
/// them.
fn base_inputs(renderer: &SkinnedMeshRenderer, vertex_count: usize) -> DeformInputs<'_> {
    DeformInputs {
        renderer,
        vertex_count,
        source_vertices: None,
        morph_targets: renderer.morph_targets_internal().map(Arc::as_ref),
    }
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
    let layout = DeformationInputLayout::new(7, 4, 3);
    assert_eq!(layout.influence_words, 0);
    assert_eq!(layout.morph_words, 7);
    assert_eq!(layout.matrix_words, 15);
    assert_eq!(layout.total_words, 63);

    let unskinned = DeformationInputLayout::new(0, 2, 0);
    assert_eq!(unskinned.morph_words, 0);
    assert_eq!(unskinned.total_words, 4);
    assert_eq!(DeformationInputLayout::new(0, 0, 0).total_words, 1);
}

/// Six influences on one vertex, none on the next and one on the last.
fn six_none_one() -> SkinInfluences {
    let mut list: Vec<_> = (0..6).map(|joint| influence(joint, 1.0)).collect();
    list.push(influence(65_535, 0.5));
    influences(vec![6, 0, 1], list)
}

#[test]
fn influence_packing_runs_each_vertex_from_its_start_word_to_the_next() {
    let mut renderer = SkinnedMeshRenderer::default();
    renderer.set_skin_influences(six_none_one());
    let deform = base_inputs(&renderer, 3);
    let words = pack_influences(&deform);

    assert_eq!(words.len(), deform.influence_section_words());
    assert_eq!(&words[..4], &[4, 16, 16, 18]);
    let sixth = (1.0_f32 / 6.0).to_bits();
    for (pair, joint) in words[4..16].chunks(2).zip(0_u32..) {
        assert_eq!(pair, [joint, sixth]);
    }
    assert_eq!(&words[16..], &[65_535, 1.0_f32.to_bits()]);
}

#[test]
fn level_influence_packing_reads_each_vertex_through_its_source() {
    let mut renderer = SkinnedMeshRenderer::default();
    renderer.set_skin_influences(six_none_one());
    let level = DeformInputs {
        renderer: &renderer,
        vertex_count: 3,
        source_vertices: Some(&[2, 1, 0]),
        morph_targets: None,
    };
    let words = pack_influences(&level);

    assert_eq!(words.len(), level.influence_section_words());
    assert_eq!(&words[..6], &[4, 6, 6, 18, 65_535, 1.0_f32.to_bits()]);
    assert_eq!(&words[6..8], &[0, (1.0_f32 / 6.0).to_bits()]);
    assert_eq!(words.len(), 18);
    assert!(level.vertex_influences(1).is_empty());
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
    let layout = renderer_layout(&renderer, 3, None);
    let words = pack_deformation_inputs(&base_inputs(&renderer, 3), layout);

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
    let layout = renderer_layout(&renderer, 3, None);
    let params = deformation_params(&base_inputs(&renderer, 3), layout);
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
    let layout = renderer_layout(&renderer, 3, None);
    let params = deformation_params(&base_inputs(&renderer, 3), layout);
    assert_eq!(layout.morph_words, 0);
    assert_eq!(params.flags, FLAG_HISTORY);
}

#[test]
fn deformation_validation_rejects_mismatched_or_invalid_inputs() {
    let mesh = triangle_mesh(MeshVertexAttributes::PositionNormalUV);
    let mut renderer = test_renderer();
    assert!(valid_deformation_inputs(&mesh, &mesh, &renderer, None));

    renderer.set_skin_influences(influences(vec![1; 3], vec![SkinInfluence::default(); 3]));
    assert!(!valid_deformation_inputs(&mesh, &mesh, &renderer, None));
    renderer.set_skin_influences(influences(vec![1, 0, 1], vec![influence(0, 1.0); 2]));
    assert!(
        !valid_deformation_inputs(&mesh, &mesh, &renderer, None),
        "a vertex without influences has nothing to blend"
    );

    let mut renderer = test_renderer();
    renderer.set_skin_influences(rigid_influences(2));
    assert!(!valid_deformation_inputs(&mesh, &mesh, &renderer, None));

    let mut renderer = test_renderer();
    renderer.set_skin_matrices(vec![glam::Mat4::from_cols_array(&[f32::NAN; 16]).to_script()]);
    assert!(!valid_deformation_inputs(&mesh, &mesh, &renderer, None));

    let mut renderer = test_renderer();
    renderer.set_morphs_internal(
        morph_set(3, vec![(vec![[f32::INFINITY, 0.0, 0.0]; 3], Vec::new())]),
        vec![weight(0, 1.0)],
    );
    assert!(!valid_deformation_inputs(&mesh, &mesh, &renderer, None));

    let mut renderer = test_renderer();
    renderer.set_morphs_internal(two_targets(), vec![weight(0, 1.0); 3]);
    assert!(!valid_deformation_inputs(&mesh, &mesh, &renderer, None));
}

/// A mesh of `vertex_count` vertices at the origin.
fn mesh_of(vertex_count: usize) -> Arc<Mesh> {
    Arc::new(acacia_mesh::engine::mesh_from_data(acacia_mesh::engine::MeshData {
        positions: vec![[0.0; 3]; vertex_count],
        indices: (0..vertex_count as u32).collect(),
        ..Default::default()
    }))
}

/// Influences for a `vertex_count`-vertex base mesh: vertex `v` has `v + 1`,
/// all on joint 0, so their count tells the vertices apart.
fn numbered_influences(vertex_count: usize) -> SkinInfluences {
    let counts: Vec<u8> = (1..=vertex_count as u8).collect();
    let total = counts.iter().map(|&count| usize::from(count)).sum();
    influences(counts, vec![influence(0, 1.0); total])
}

#[test]
fn level_validation_checks_source_vertices_against_both_meshes_and_the_skin() {
    let base = mesh_of(5);
    let level = triangle_mesh(MeshVertexAttributes::PositionNormalUV);
    let mut renderer = test_renderer();
    renderer.set_skin_influences(numbered_influences(5));
    assert!(
        !valid_deformation_inputs(&base, &level, &renderer, None),
        "without a map a mesh must be the base mesh itself"
    );
    assert!(valid_deformation_inputs(&base, &level, &renderer, Some(&[4, 0, 2])));
    assert!(SkinnedMeshGpuStore::maps_level(&renderer, &base, &level, &[4, 0, 2]));
    assert!(
        !valid_deformation_inputs(&base, &level, &renderer, Some(&[4, 0])),
        "one source vertex per level vertex"
    );
    assert!(!SkinnedMeshGpuStore::maps_level(&renderer, &base, &level, &[4, 0]));
    assert!(
        !valid_deformation_inputs(&base, &level, &renderer, Some(&[4, 0, 5])),
        "a source past the base mesh"
    );
    assert!(!SkinnedMeshGpuStore::maps_level(&renderer, &base, &level, &[4, 0, 5]));

    renderer.set_skin_influences(numbered_influences(6));
    assert!(
        !valid_deformation_inputs(&base, &level, &renderer, Some(&[4, 0, 2])),
        "a skin for another base mesh deforms no level of this one"
    );
    assert!(!SkinnedMeshGpuStore::maps_level(&renderer, &base, &level, &[4, 0, 2]));
    renderer.set_skin_influences(numbered_influences(4));
    assert!(
        !valid_deformation_inputs(&base, &level, &renderer, Some(&[3, 0, 2])),
        "a level's sources within the skin do not make up for a short skin"
    );

    let unskinned = SkinnedMeshRenderer::default();
    assert!(valid_deformation_inputs(&base, &level, &unskinned, Some(&[4, 4, 4])));
    assert!(SkinnedMeshGpuStore::maps_level(&unskinned, &base, &level, &[4, 4, 4]));
    assert!(!valid_deformation_inputs(&base, &level, &unskinned, Some(&[5, 5, 5])));
    assert!(!valid_deformation_inputs(
        &base,
        &level,
        &unskinned,
        Some(&[0, 1, 2, 3])
    ));
    assert!(
        !valid_deformation_inputs(&base, &mesh_of(0), &unskinned, Some(&[])),
        "an empty level"
    );
}

#[test]
fn level_inputs_gather_influences_and_take_the_level_vertex_count() {
    let mut renderer = test_renderer();
    let influences = numbered_influences(5);
    renderer.set_skin_influences(influences.clone());
    let base_targets = morph_set(5, vec![(vec![[1.0, 0.0, 0.0]; 5], Vec::new())]);
    let level_targets = base_targets.for_level(&[4, 0, 2]);
    renderer.set_morphs_internal(base_targets, vec![weight(0, 1.0)]);

    let base = base_inputs(&renderer, 5);
    for vertex in 0..5 {
        assert_eq!(Some(base.vertex_influences(vertex)), influences.vertex(vertex));
    }
    let level = DeformInputs {
        renderer: &renderer,
        vertex_count: 3,
        source_vertices: Some(&[4, 0, 2]),
        morph_targets: Some(&level_targets),
    };
    for (vertex, source) in [4, 0, 2].into_iter().enumerate() {
        assert_eq!(Some(level.vertex_influences(vertex)), influences.vertex(source));
    }

    let layout = renderer_layout(&renderer, 3, Some(&[4, 0, 2]));
    assert_eq!(layout.morph_words, 3 + 1 + (5 + 1 + 3) * 2);
    let words = pack_deformation_inputs(&level, layout);
    assert_eq!(&words[..layout.morph_words], pack_influences(&level).as_slice());
    let params = deformation_params(&level, layout);
    assert_eq!(params.vertex_count, 3);
    assert_eq!(
        params.morph_vertex_count, 3,
        "the level reads the deltas gathered onto it"
    );
    assert_eq!(deformation_params(&base, layout).morph_vertex_count, 5);
}

#[test]
fn an_entry_level_is_one_mesh_through_one_map() {
    let renderer = SkinnedMeshRenderer::default();
    let mesh = mesh_of(3);
    let level = EntryLevel::new(Arc::clone(&mesh), Some(&[4, 0, 2]), &renderer, []);
    assert!(level.is(&mesh, Some(&[4, 0, 2])));
    assert!(!level.is(&mesh, Some(&[4, 0, 1])), "a new map rebuilds the entry");
    assert!(!level.is(&mesh, None));
    assert!(!level.is(&mesh_of(3), Some(&[4, 0, 2])), "another mesh, however alike");
    let base = EntryLevel::new(Arc::clone(&mesh), None, &renderer, []);
    assert!(base.is(&mesh, None));
    assert!(!base.is(&mesh, Some(&[0, 1, 2])));
    assert!(needs_skinned_recreate(
        64,
        64,
        GpuBufferId::PLACEHOLDER,
        GpuBufferId::PLACEHOLDER,
        0,
        0,
        level.is(&mesh, Some(&[4, 0, 1])),
    ));
}

#[test]
fn a_level_gathers_the_renderer_morph_targets_and_the_base_binds_them_whole() {
    let mut renderer = SkinnedMeshRenderer::default();
    let base = EntryLevel::new(mesh_of(3), None, &renderer, []);
    assert!(base.morph_source.is_none() && base.morph_targets.is_none());

    let targets = morph_set(
        5,
        vec![(vec![[1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [3.0, 0.0, 0.0]], Vec::new())],
    );
    renderer.set_morphs_internal(Arc::clone(&targets), vec![weight(0, 1.0)]);
    let base = EntryLevel::new(mesh_of(5), None, &renderer, []);
    assert!(Arc::ptr_eq(base.morph_source.as_ref().unwrap(), &targets));
    assert!(Arc::ptr_eq(base.morph_targets.as_ref().unwrap(), &targets));

    let level = EntryLevel::new(mesh_of(2), Some(&[2, 0]), &renderer, [&base]);
    assert!(
        Arc::ptr_eq(level.morph_source.as_ref().unwrap(), &targets),
        "a level remembers the targets it gathered from"
    );
    let gathered = level.morph_targets.as_ref().unwrap();
    assert_eq!(gathered.vertex_count(), 2);
    assert_eq!(gathered.target(0).positions, [[3.0, 0.0, 0.0], [1.0, 0.0, 0.0]]);
    let inputs = level.inputs(&renderer, 2);
    assert_eq!(inputs.source_vertices, Some([2, 0].as_slice()));
    assert!(std::ptr::eq(inputs.morph_targets.unwrap(), gathered.as_ref()));
}

#[test]
fn entities_at_one_level_share_its_gathered_morph_deltas() {
    let targets = two_targets();
    let mut renderer = SkinnedMeshRenderer::default();
    renderer.set_morphs_internal(Arc::clone(&targets), vec![weight(0, 1.0)]);
    let mesh = mesh_of(2);
    let first = EntryLevel::new(Arc::clone(&mesh), Some(&[2, 0]), &renderer, []);
    let gathered = |level: &EntryLevel| Arc::clone(level.morph_targets.as_ref().unwrap());

    let second = EntryLevel::new(Arc::clone(&mesh), Some(&[2, 0]), &renderer, [&first]);
    assert!(Arc::ptr_eq(&gathered(&second), &gathered(&first)));

    let other_mesh = EntryLevel::new(mesh_of(2), Some(&[2, 0]), &renderer, [&first]);
    assert!(!Arc::ptr_eq(&gathered(&other_mesh), &gathered(&first)), "another mesh");
    let other_map = EntryLevel::new(Arc::clone(&mesh), Some(&[1, 0]), &renderer, [&first]);
    assert!(!Arc::ptr_eq(&gathered(&other_map), &gathered(&first)), "another map");
    let mut other_renderer = SkinnedMeshRenderer::default();
    other_renderer.set_morphs_internal(two_targets(), vec![weight(0, 1.0)]);
    let other_source = EntryLevel::new(Arc::clone(&mesh), Some(&[2, 0]), &other_renderer, [&first]);
    assert!(
        !Arc::ptr_eq(&gathered(&other_source), &gathered(&first)),
        "another morph source"
    );
}

#[test]
fn a_rebound_level_keeps_its_own_gather_until_its_targets_change() {
    let mut renderer = SkinnedMeshRenderer::default();
    renderer.set_morphs_internal(two_targets(), vec![weight(0, 1.0)]);
    let level = EntryLevel::new(mesh_of(2), Some(&[2, 0]), &renderer, []);
    let gathered = Arc::clone(level.morph_targets.as_ref().unwrap());

    let rebound = level.with_morphs(&renderer, []);
    assert!(
        Arc::ptr_eq(rebound.morph_targets.as_ref().unwrap(), &gathered),
        "a rebind for a bigger layout reuses the deltas, even as the store's only entry"
    );
    assert!(rebound.is(&level.mesh, Some(&[2, 0])));

    let retargeted = two_targets();
    renderer.set_morphs_internal(Arc::clone(&retargeted), vec![weight(0, 1.0)]);
    let rebound = level.with_morphs(&renderer, []);
    assert!(Arc::ptr_eq(rebound.morph_source.as_ref().unwrap(), &retargeted));
    assert!(!Arc::ptr_eq(rebound.morph_targets.as_ref().unwrap(), &gathered));
}

#[test]
fn unskinned_renderers_deform_with_skinning_off() {
    let mesh = triangle_mesh(MeshVertexAttributes::PositionNormal);
    let mut renderer = SkinnedMeshRenderer::default();
    assert!(valid_deformation_inputs(&mesh, &mesh, &renderer, None));
    renderer.set_morphs_internal(two_targets(), vec![weight(1, 0.5)]);
    assert!(valid_deformation_inputs(&mesh, &mesh, &renderer, None));

    renderer.set_skin_matrices(vec![Matrix4x4::IDENTITY]);
    assert!(
        !valid_deformation_inputs(&mesh, &mesh, &renderer, None),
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
    assert!(valid_deformation_inputs(&mesh, &mesh, &renderer, None));

    // Zero-weight influences may carry an out-of-range joint index safely.
    let zero_tail = [influence(0, 1.0), influence(99, 0.0), influence(99, 0.0)];
    renderer.set_skinning(vec![Matrix4x4::IDENTITY], influences(vec![3; 3], zero_tail.repeat(3)));
    assert!(valid_deformation_inputs(&mesh, &mesh, &renderer, None));

    // A weighted influence names a joint the matrices hold.
    renderer.set_skinning(
        vec![Matrix4x4::IDENTITY],
        influences(
            vec![2, 1, 1],
            vec![
                influence(0, 1.0),
                influence(1, 0.5),
                influence(0, 1.0),
                influence(0, 1.0),
            ],
        ),
    );
    assert!(!valid_deformation_inputs(&mesh, &mesh, &renderer, None));
    renderer.set_skin_matrices(vec![Matrix4x4::IDENTITY; 2]);
    assert!(valid_deformation_inputs(&mesh, &mesh, &renderer, None));

    // Every vertex needs some weight.
    renderer.set_skinning(
        vec![Matrix4x4::IDENTITY],
        influences(
            vec![1; 3],
            vec![influence(0, 1.0), influence(0, 0.0), influence(0, 1.0)],
        ),
    );
    assert!(!valid_deformation_inputs(&mesh, &mesh, &renderer, None));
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
    let layout = renderer_layout(&renderer, 3, None);
    let params = deformation_params(&base_inputs(&renderer, 3), layout);

    let idle = plan_skinned_update(
        renderer.influences_revision(),
        renderer.morph_revision_internal(),
        renderer.skin_matrices_revision(),
        params,
        &base_inputs(&renderer, 3),
        layout,
    );
    assert!(!idle.upload_influences);
    assert!(!idle.upload_morph_weights);
    assert!(!idle.upload_skin_matrices);
    assert!(!idle.upload_params);

    renderer.set_skin_matrices(vec![Matrix4x4::IDENTITY]);
    let mat_only = plan_skinned_update(
        renderer.influences_revision(),
        renderer.morph_revision_internal(),
        renderer.skin_matrices_revision() - 1,
        params,
        &base_inputs(&renderer, 3),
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
        &base_inputs(&renderer, 3),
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
    let layout = renderer_layout(&renderer, 3, None);
    let params = deformation_params(&base_inputs(&renderer, 3), layout);
    let mut state = SkinnedInputState::new(
        GpuBufferId::PLACEHOLDER,
        GpuBufferId::PLACEHOLDER,
        params,
        layout,
        &renderer,
    );
    let mut buffers = BufferStore::new();
    let mut uploads = FrameUploadBatch::new();

    assert!(update_skinned_input_state(&mut state, &base_inputs(&renderer, 3), &buffers, &mut uploads).is_ok());
    assert_eq!(state.geometry_revision, renderer.geometry_revision_internal());

    renderer.set_skin_matrices(vec![Matrix4x4::IDENTITY]);
    assert!(update_skinned_input_state(&mut state, &base_inputs(&renderer, 3), &buffers, &mut uploads).is_err());
    assert_ne!(state.skin_matrices_revision, renderer.skin_matrices_revision());

    let mut influence_state = SkinnedInputState::new(
        GpuBufferId::PLACEHOLDER,
        GpuBufferId::PLACEHOLDER,
        params,
        layout,
        &renderer,
    );
    renderer.set_skin_influences(influences(vec![2; 3], vec![influence(0, 0.5); 6]));
    assert!(
        update_skinned_input_state(&mut influence_state, &base_inputs(&renderer, 3), &buffers, &mut uploads).is_err()
    );
    assert_ne!(influence_state.influences_revision, renderer.influences_revision());

    let mut morph_state = SkinnedInputState::new(
        GpuBufferId::PLACEHOLDER,
        GpuBufferId::PLACEHOLDER,
        params,
        layout,
        &renderer,
    );
    renderer.set_morphs_internal(targets, vec![weight(0, 0.25)]);
    assert!(update_skinned_input_state(&mut morph_state, &base_inputs(&renderer, 3), &buffers, &mut uploads).is_err());
    assert_ne!(morph_state.morph_revision, renderer.morph_revision_internal());

    let mut params_state = SkinnedInputState::new(
        GpuBufferId::PLACEHOLDER,
        GpuBufferId::PLACEHOLDER,
        DeformationParams {
            morph_count: 99,
            ..deformation_params(&base_inputs(&renderer, 3), layout)
        },
        layout,
        &renderer,
    );
    assert!(update_skinned_input_state(&mut params_state, &base_inputs(&renderer, 3), &buffers, &mut uploads).is_err());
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
