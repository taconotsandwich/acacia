use super::*;

#[test]
fn build_plan_filters_skips_packs_gi_overrides_and_routes_pipeline_specs() {
    let mut lists = DrawLists::new();
    assert!(build_transparent_plan_unpooled(&lists, None, true, 256).is_none());

    // Authored draw with empty pipelines or zero indices, and builtin draws missing TRANSPARENT,
    // bind group, index_count, or instances are skipped.
    lists.authored_transparent.push(AuthoredDrawCommand {
        entity: Entity::new(1, 0),
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: gpu_mesh(3, 1 << 32),
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_group: GpuBindGroupId::PLACEHOLDER,
        slot: 0,
        pipelines: Arc::from([]),
        tag: acacia_render::material::MaterialPassTag::TRANSPARENT,
        sort_key: SortKey::encode(0, 0, 0, 1),
        crossfade: false,
        instances: None,
    });
    lists.authored_transparent.push(AuthoredDrawCommand {
        entity: Entity::new(1, 0),
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: gpu_mesh(0, 1 << 32),
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_group: GpuBindGroupId::PLACEHOLDER,
        slot: 0,
        pipelines: Arc::from([GpuRenderPipelineId::from_bits(1 << 32).unwrap()]),
        tag: acacia_render::material::MaterialPassTag::TRANSPARENT,
        sort_key: SortKey::encode(0, 0, 0, 1),
        crossfade: false,
        instances: None,
    });
    lists.transparent.push(DrawCommand {
        material_passes: MaterialPassMask::FORWARD,
        material_bind_groups: MaterialPassBindGroups::for_passes(
            MaterialPassMask::FORWARD,
            GpuBindGroupId::PLACEHOLDER,
        ),
        ..transparent_cmd(2, 1, 1 << 32, 1 << 32, 6, 0, 0)
    });
    lists.transparent.push(DrawCommand {
        material_bind_groups: MaterialPassBindGroups::default(),
        ..transparent_cmd(3, 2, 1 << 32, 1 << 32, 6, 0, 0)
    });
    lists.transparent.push(transparent_cmd(3, 2, 1 << 32, 1 << 32, 0, 0, 0));
    lists.transparent.push(DrawCommand {
        instances: Some(InstanceRange { first: 5, count: 0 }),
        ..transparent_cmd(4, 3, 1 << 32, 1 << 32, 6, 0, 0)
    });
    assert!(build_transparent_plan_unpooled(&lists, None, true, 256).is_none());

    // Add PBR entity draw with lightmap UVs + crossfade, and PBR static batch range (crossfade suppressed).
    let mut uv1_cmd = DrawCommand {
        pipeline_kind: MaterialPipelineKind::Pbr,
        crossfade: true,
        double_sided: true,
        ..transparent_cmd(10, 4, 1 << 32, 1 << 32, 12, 2, 5)
    };
    uv1_cmd.gpu_mesh.has_lightmap_uvs = true;
    lists.transparent.push(uv1_cmd);
    lists.transparent.push(DrawCommand {
        pipeline_kind: MaterialPipelineKind::Lit,
        crossfade: true,
        instances: Some(InstanceRange { first: 8, count: 2 }),
        ..transparent_cmd(11, 0, 2 << 32, 1 << 32, 12, 2, 6)
    });
    lists.transparent.push(DrawCommand {
        pipeline_kind: MaterialPipelineKind::Stylized,
        crossfade: true,
        ..transparent_cmd(12, 10, 3 << 32, 1 << 32, 12, 2, 7)
    });

    let gi_map = HashMap::from([(10u32, 77u32)]);
    let spec_plan = build_transparent_plan_unpooled(&lists, Some(&gi_map), true, 256).expect("multi-pipeline plan");
    assert_eq!(
        spec_plan.groups[0].key.pipeline,
        BatchPipelineSpec::Pbr {
            crossfade: true,
            double_sided: true,
            shader: crate::draw::DrawShader::Builtin
        }
    );
    assert_eq!(
        spec_plan.groups[1].key.pipeline,
        BatchPipelineSpec::Lit {
            alpha: AlphaVariant::Blend,
            crossfade: false,
        },
        "static batch range must suppress crossfade variant"
    );
    assert_eq!(
        spec_plan.groups[2].key.pipeline,
        BatchPipelineSpec::Stylized {
            alpha: AlphaVariant::Blend,
            crossfade: true,
        }
    );
    assert_eq!(spec_plan.candidates[0].gi_override, 77);
    assert_eq!(spec_plan.candidates[1].gi_override, KEEP_GI_SENTINEL);
    assert_eq!(spec_plan.candidates[2].gi_override, KEEP_GI_SENTINEL);
    assert_eq!(spec_plan.candidates[3].gi_override, 0);

    // Verify SingleGroupUniform packing and params on one shared group.
    let mut single = DrawLists::new();
    let mut single_uv = transparent_cmd(10, 4, 1 << 32, 1 << 32, 12, 2, 5);
    single_uv.gpu_mesh.has_lightmap_uvs = true;
    single.transparent.push(single_uv);
    single.transparent.push(DrawCommand {
        instances: Some(InstanceRange { first: 8, count: 2 }),
        ..transparent_cmd(11, 0, 1 << 32, 1 << 32, 12, 2, 6)
    });
    let plan = build_transparent_plan_unpooled(&single, Some(&gi_map), false, 256).expect("single group plan");
    assert_eq!(plan.mode, TransparentDispatchMode::SingleGroupUniform);
    assert_eq!(plan.candidates.len(), 3);
    assert_eq!(plan.groups.len(), 1);
    assert_eq!(plan.compacted_instance_slots, 3);
    assert_eq!(plan.indirect_arg_count, 1);
    assert_eq!(plan.cull_workgroups(), 1);
    assert_eq!(plan.candidate_workgroups(), 1);
    assert_eq!(plan.group_workgroups(), 1);
    assert_eq!(plan.sort_entries_bytes(), 4 * 16);
    assert_eq!(plan.indirect_args_bytes(), INDIRECT_ARGS_STRIDE);
    assert_eq!(plan.compacted_instances_bytes(), 3 * INSTANCE_DATA_BYTES as u64);

    let words = plan.packed_input_words();
    assert_eq!(words.len(), 3 * CANDIDATE_WORDS + GROUP_WORDS);
    assert_eq!(words[0], 4);
    assert_eq!(words[3], 10);
    assert_eq!(words[4], 77);
    assert_eq!(words[CANDIDATE_WORDS + 4], KEEP_GI_SENTINEL);
    assert_eq!(words[3 * CANDIDATE_WORDS + 4], 3);

    let view = ViewCullParams {
        frustum_planes: [[0.0; 4]; 6],
        camera_position: [0.0, 0.0, 0.0, 1.0],
        culling_mask: 0x0f,
    };
    let params = plan.build_params(view);
    assert_eq!(params.candidate_count, 3);
    assert_eq!(params.padded_count, 4);
    assert_eq!(params.group_count, 1);
    assert_eq!(params.groups_word_offset, (3 * CANDIDATE_WORDS) as u32);
    assert_eq!(params.compact_stride, 1);
    assert_eq!(params.indirect_first_instance, 0);
    assert_eq!(params.mode, TransparentDispatchMode::SingleGroupUniform as u32);

    assert_eq!(
        build_draw_steps(&plan),
        vec![TransparentDrawStep {
            group_index: 0,
            slice: None,
            indirect_offset_bytes: 0,
            indirect_count: 1,
        }]
    );
}

#[test]
fn build_plan_and_draw_steps_cover_multi_mesh_interleaved_and_grouped_layer_order() {
    // Single group, distinct mesh spans -> SingleGroupMultiMesh.
    let mut multi_mesh = DrawLists::new();
    multi_mesh
        .transparent
        .push(transparent_cmd(1, 0, 1 << 32, 1 << 32, 6, 0, 0));
    multi_mesh
        .transparent
        .push(transparent_cmd(2, 1, 1 << 32, 1 << 32, 12, 0, 0));
    let plan_fi = build_transparent_plan_unpooled(&multi_mesh, None, true, 256).unwrap();
    assert_eq!(plan_fi.mode, TransparentDispatchMode::SingleGroupMultiMesh);
    assert!(!plan_fi.groups[0].uniform_mesh);
    assert_eq!(
        build_draw_steps(&plan_fi),
        vec![TransparentDrawStep {
            group_index: 0,
            slice: None,
            indirect_offset_bytes: 0,
            indirect_count: 2,
        }]
    );

    let plan_no_fi = build_transparent_plan_unpooled(&multi_mesh, None, false, 256).unwrap();
    assert_eq!(plan_no_fi.compact_stride, 16);
    assert_eq!(plan_no_fi.compacted_instance_slots, 32);
    assert_eq!(
        build_draw_steps(&plan_no_fi),
        vec![
            TransparentDrawStep {
                group_index: 0,
                slice: Some((0, 1)),
                indirect_offset_bytes: 0,
                indirect_count: 1,
            },
            TransparentDrawStep {
                group_index: 0,
                slice: Some((16, 1)),
                indirect_offset_bytes: INDIRECT_ARGS_STRIDE,
                indirect_count: 1,
            },
        ]
    );

    // Two groups within MAX_INTERLEAVED_SLOTS -> Interleaved.
    let mut interleaved = DrawLists::new();
    interleaved
        .transparent
        .push(transparent_cmd(1, 0, 1 << 32, 1 << 32, 6, 0, 0));
    interleaved.authored_transparent.push(AuthoredDrawCommand {
        entity: Entity::new(2, 0),
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: gpu_mesh(6, 2 << 32),
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_group: GpuBindGroupId::from_bits(2 << 32).unwrap(),
        slot: 1,
        pipelines: Arc::from([GpuRenderPipelineId::from_bits(1 << 32).unwrap()]),
        tag: acacia_render::material::MaterialPassTag::TRANSPARENT,
        sort_key: SortKey::encode(0, 0, 0, 2),
        crossfade: false,
        instances: None,
    });
    let inter_plan = build_transparent_plan_unpooled(&interleaved, None, false, 256).unwrap();
    assert_eq!(inter_plan.mode, TransparentDispatchMode::Interleaved);
    assert_eq!(inter_plan.indirect_arg_count, 4);
    let inter_steps = build_draw_steps(&inter_plan);
    assert_eq!(inter_steps.len(), 4);
    assert_eq!(inter_steps[0].slice, Some((0, 1)));
    assert_eq!(inter_steps[1].slice, None);
    assert_eq!(inter_steps[2].slice, Some((16, 1)));
    assert_eq!(inter_steps[2].indirect_offset_bytes, 2 * INDIRECT_ARGS_STRIDE);

    // Many groups exceeding MAX_INTERLEAVED_SLOTS -> Grouped, mixing uniform and multi-mesh groups,
    // and verifying that an earlier command with sort_layer=2 is sorted AFTER sort_layer=0 groups!
    let mut grouped = DrawLists::new();
    for g in 0..24u64 {
        let bg_bits = (g + 1) << 32;
        let sort_layer = if g == 0 { 2 } else { 0 };
        for k in 0..22u32 {
            let index_count = if g == 2 && k == 1 { 18 } else { 6 };
            grouped.transparent.push(transparent_cmd(
                g as u32 * 30 + k,
                g as u32 * 30 + k,
                bg_bits,
                1 << 32,
                index_count,
                sort_layer,
                0,
            ));
        }
    }
    assert_eq!(grouped.transparent.len(), 528);
    let grouped_fi = build_transparent_plan_unpooled(&grouped, None, true, 256).unwrap();
    assert_eq!(grouped_fi.mode, TransparentDispatchMode::Grouped);
    // Original g=0 had sort_layer=2, so it moves to the final group slot (index 23);
    // g=1 becomes group 0 and g=2 becomes group 1.
    assert_eq!(
        grouped_fi.groups[0].key.material_bind_group,
        GpuBindGroupId::from_bits(2 << 32).unwrap()
    );
    assert_eq!(
        grouped_fi.groups[23].key.material_bind_group,
        GpuBindGroupId::from_bits(1 << 32).unwrap()
    );
    assert_eq!(grouped_fi.candidates[0].group_id, 23);
    assert_eq!(grouped_fi.candidates[22].group_id, 0);
    assert!(grouped_fi.groups[0].uniform_mesh);
    assert!(!grouped_fi.groups[1].uniform_mesh);
    assert_eq!(grouped_fi.groups[0].compact_offset, 0);
    assert_eq!(grouped_fi.groups[1].compact_offset, 22);
    assert_eq!(grouped_fi.groups[1].indirect_offset, 1);
    assert_eq!(grouped_fi.groups[2].indirect_offset, 23);

    let grouped_fi_steps = build_draw_steps(&grouped_fi);
    assert_eq!(grouped_fi_steps.len(), 24);
    assert_eq!(grouped_fi_steps[0].indirect_count, 1);
    assert_eq!(grouped_fi_steps[1].indirect_count, 22);
    assert_eq!(grouped_fi_steps[1].indirect_offset_bytes, INDIRECT_ARGS_STRIDE);

    let grouped_no_fi = build_transparent_plan_unpooled(&grouped, None, false, 256).unwrap();
    assert_eq!(grouped_no_fi.groups[0].compact_offset, 0);
    assert_eq!(grouped_no_fi.groups[0].compact_stride, 1);
    assert_eq!(grouped_no_fi.groups[1].compact_offset, 32);
    assert_eq!(grouped_no_fi.groups[1].compact_stride, 16);
    assert_eq!(grouped_no_fi.groups[2].compact_offset, align_up_u32(32 + 22 * 16, 16));

    let grouped_no_fi_steps = build_draw_steps(&grouped_no_fi);
    assert_eq!(
        grouped_no_fi_steps[0],
        TransparentDrawStep {
            group_index: 0,
            slice: Some((0, 22)),
            indirect_offset_bytes: 0,
            indirect_count: 1,
        }
    );
    assert_eq!(
        grouped_no_fi_steps[1],
        TransparentDrawStep {
            group_index: 1,
            slice: Some((32, 1)),
            indirect_offset_bytes: INDIRECT_ARGS_STRIDE,
            indirect_count: 1,
        }
    );
    assert_eq!(
        grouped_no_fi_steps[2],
        TransparentDrawStep {
            group_index: 1,
            slice: Some((48, 1)),
            indirect_offset_bytes: 2 * INDIRECT_ARGS_STRIDE,
            indirect_count: 1,
        }
    );
}

#[test]
fn graph_batches_group_by_pipeline_and_sidedness() {
    use crate::opaque_batches::{
        OpaqueBucket,
        builder::{build_opaque_batch_plan, push_builtin_bucket},
    };
    let mut lists = DrawLists::new();
    let mut opaque = Vec::new();
    let mut pool = acacia_render3d::MeshPool::new();
    let mut expected = Vec::new();
    for (slot, (id, double_sided)) in [(2, false), (1, false), (2, false), (1, true)].into_iter().enumerate() {
        let pipeline = GpuRenderPipelineId::from_parts(id, 1).unwrap();
        let mut cmd = transparent_cmd(slot as u32, slot as u32, 1 << 32, 1 << 32, 3, 0, 0);
        cmd.pipeline_override = Some(pipeline);
        cmd.double_sided = double_sided;
        lists.transparent.push(cmd);
        let mut cmd = transparent_cmd(slot as u32, slot as u32, 1 << 32, 1 << 32, 3, 0, 0);
        cmd.pipeline_override = Some(pipeline);
        cmd.double_sided = double_sided;
        cmd.material_passes = MaterialPassMask::FORWARD;
        cmd.material_bind_groups = MaterialPassBindGroups::for_passes(cmd.material_passes, GpuBindGroupId::PLACEHOLDER);
        push_builtin_bucket(
            &[cmd],
            OpaqueBucket::Unlit,
            MaterialPassMask::FORWARD,
            &HashMap::new(),
            &mut pool,
            &acacia_gpu::BufferStore::new(),
            &mut opaque,
        );
        let spec = BatchPipelineSpec::ShaderGraph { pipeline, double_sided };
        assert_eq!(opaque[slot].pipeline, spec);
        assert_eq!(spec.double_sided(), double_sided);
        expected.push(spec);
    }
    let plan = build_transparent_plan_unpooled(&lists, None, true, 256).unwrap();
    assert_eq!(plan.groups.len(), 3);
    for (candidate, spec) in plan.candidates.iter().zip(&expected) {
        assert_eq!(&plan.groups[candidate.group_id as usize].key.pipeline, spec);
    }
    let batches = build_opaque_batch_plan(opaque, vec![15], true, 256);
    let keys: Vec<_> = batches
        .runs_for(OpaqueBucket::Unlit)
        .iter()
        .map(|run| &run.pipeline)
        .collect();
    assert_eq!(keys, [&expected[1], &expected[0], &expected[3]]);
}
