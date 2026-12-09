use super::*;

#[test]
fn draw_lists_clear() {
    let mut lists = DrawLists::new();
    assert!(lists.unlit.is_empty());
    assert!(lists.lit.is_empty());
    assert!(lists.gbuffer.is_empty());
    lists.clear();
    assert!(lists.unlit.is_empty());
}

#[test]
fn draw_command_prefers_vertex_buffer_override() {
    let gpu_mesh = GpuMesh {
        vertex_buffer: GpuBufferId::PLACEHOLDER,
        index_buffer: GpuBufferId::PLACEHOLDER,
        vertex_count: 3,
        index_count: 3,
        vertex_format: acacia_mesh::MeshVertexAttributes::Position,
        has_lightmap_uvs: false,
    };
    let override_buffer = GpuBufferId::from_bits(1 << 32).unwrap();
    let cmd = DrawCommand {
        entity_index: 0,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh,
        vertex_buffer_override: Some(override_buffer),
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_groups: MaterialPassBindGroups::for_passes(
            MaterialPassMask::FORWARD,
            GpuBindGroupId::PLACEHOLDER,
        ),
        model_bind_group: GpuBindGroupId::PLACEHOLDER,
        previous_vertex_buffer: None,
        moving: false,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: MaterialPipelineKind::Unlit,
        material_passes: MaterialPassMask::FORWARD,
        casts_shadows: true,
        indirect_args_offset: None,
        sort_key: SortKey::default(),
        crossfade: false,
        double_sided: false,
        instances: None,
        lod_fade: 0.0,
        instance_row: 0,
    };

    assert_eq!(cmd.vertex_buffer(), override_buffer);
    assert_eq!(
        cmd.material_bind_group_for(MaterialPassMask::FORWARD),
        Some(GpuBindGroupId::PLACEHOLDER)
    );
    assert_eq!(cmd.material_bind_group_for(MaterialPassMask::GBUFFER), None);
}

#[test]
fn rebuild_instance_buffer_uses_sorted_draw_order() {
    let gpu_mesh = GpuMesh {
        vertex_buffer: GpuBufferId::PLACEHOLDER,
        index_buffer: GpuBufferId::PLACEHOLDER,
        vertex_count: 3,
        index_count: 3,
        vertex_format: acacia_mesh::MeshVertexAttributes::Position,
        has_lightmap_uvs: false,
    };
    let material_id = MaterialId(AssetId::NIL);
    let mut lists = DrawLists::new();
    lists.unlit.push(DrawCommand {
        entity_index: 7,
        material_id,
        gpu_mesh: gpu_mesh.clone(),
        vertex_buffer_override: None,
        model_matrix: Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0)),
        bounds_center: Vec3::new(4.0, 5.0, 6.0),
        bounds_radius: 2.0,
        material_bind_groups: MaterialPassBindGroups::for_passes(
            MaterialPassMask::FORWARD,
            GpuBindGroupId::PLACEHOLDER,
        ),
        model_bind_group: GpuBindGroupId::PLACEHOLDER,
        previous_vertex_buffer: None,
        moving: false,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: MaterialPipelineKind::Unlit,
        material_passes: MaterialPassMask::FORWARD,
        casts_shadows: true,
        indirect_args_offset: None,
        sort_key: SortKey::encode(0, 10, 0, 7),
        crossfade: false,
        double_sided: false,
        instances: None,
        lod_fade: 0.0,
        instance_row: 0,
    });
    lists.gbuffer.push(DrawCommand {
        entity_index: 3,
        material_id,
        gpu_mesh,
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::new(8.0, 9.0, 10.0),
        bounds_radius: 4.0,
        material_bind_groups: MaterialPassBindGroups::for_passes(
            MaterialPassMask::GBUFFER,
            GpuBindGroupId::PLACEHOLDER,
        ),
        model_bind_group: GpuBindGroupId::PLACEHOLDER,
        previous_vertex_buffer: None,
        moving: false,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: MaterialPipelineKind::Pbr,
        material_passes: MaterialPassMask::GBUFFER,
        casts_shadows: true,
        indirect_args_offset: None,
        sort_key: SortKey::encode(0, 0, 0, 3),
        crossfade: false,
        double_sided: false,
        instances: None,
        lod_fade: 0.0,
        instance_row: 0,
    });

    let mut instances = InstanceBuffer::with_capacity(1);
    lists.rebuild_instance_buffer(&mut instances);

    let rows = [(3, u32::MAX), (7, 0x1234_5678)].into_iter().collect();
    lists.gbuffer[0].gpu_mesh.has_lightmap_uvs = true;
    lists.apply_gi_indices(&mut instances, &rows);
    assert_eq!(instances.data()[0].gi_index, u32::MAX);
    assert_eq!(instances.data()[1].gi_index, 0);
    lists.gbuffer[0].gpu_mesh.has_lightmap_uvs = false;
    lists.apply_gi_indices(&mut instances, &rows);
    assert_eq!(
        instances.data()[0].gi_index,
        0,
        "a selected LOD without UV1 loses its baked row"
    );

    assert_eq!(instances.len(), 2);
    assert_eq!(instances.data()[0].entity_index, 3);
    assert_eq!(instances.data()[0].bounds_center, [8.0, 9.0, 10.0]);
    assert_eq!(instances.data()[0].bounds_radius, 4.0);
    assert_eq!(instances.data()[1].entity_index, 7);
    assert_eq!(instances.data()[1].bounds_center, [4.0, 5.0, 6.0]);
    assert_eq!(instances.data()[1].bounds_radius, 2.0);

    let mut indirect = IndirectDrawBuffer::new();
    lists.rebuild_indirect_draws(&mut indirect);
    assert_eq!(indirect.args()[0].first_instance, 0);
    assert_eq!(indirect.args()[1].first_instance, 1);
    assert_eq!(lists.gbuffer[0].instance_range(), 0..1);
    assert_eq!(lists.unlit[0].instance_range(), 1..2);
}

fn authored_command(entity_index: u32, phase: MaterialPassPhase) -> AuthoredDrawCommand {
    AuthoredDrawCommand {
        entity_index,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: GpuMesh {
            vertex_buffer: GpuBufferId::PLACEHOLDER,
            index_buffer: GpuBufferId::PLACEHOLDER,
            vertex_count: 3,
            index_count: 3,
            vertex_format: acacia_mesh::MeshVertexAttributes::Position,
            has_lightmap_uvs: false,
        },
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_group: GpuBindGroupId::PLACEHOLDER,
        model_bind_group: GpuBindGroupId::PLACEHOLDER,
        pipelines: Arc::from([GpuRenderPipelineId::PLACEHOLDER]),
        phase,
        indirect_args_offset: None,
        sort_key: SortKey::encode(0, entity_index as u16, 0, entity_index),
        crossfade: false,
    }
}

fn lod_command(entity_index: u32, lod_fade: f32, instances: Option<InstanceRange>) -> DrawCommand {
    DrawCommand {
        entity_index,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: GpuMesh {
            vertex_buffer: GpuBufferId::PLACEHOLDER,
            index_buffer: GpuBufferId::PLACEHOLDER,
            vertex_count: 3,
            index_count: 3,
            vertex_format: acacia_mesh::MeshVertexAttributes::Position,
            has_lightmap_uvs: false,
        },
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_groups: MaterialPassBindGroups::for_passes(
            MaterialPassMask::FORWARD,
            GpuBindGroupId::PLACEHOLDER,
        ),
        model_bind_group: GpuBindGroupId::PLACEHOLDER,
        previous_vertex_buffer: None,
        moving: false,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: MaterialPipelineKind::Lit,
        material_passes: MaterialPassMask::FORWARD,
        casts_shadows: true,
        indirect_args_offset: None,
        sort_key: SortKey::default(),
        crossfade: lod_fade != 0.0,
        double_sided: false,
        instances,
        lod_fade,
        instance_row: 0,
    }
}

/// The two draws of a crossfading entity each get their own row, carrying
/// their own signed factor, after every row that dithers nothing: the order
/// the instance buffer keeps. Each draw reads its row directly and through
/// its indirect arguments.
#[test]
fn crossfading_draws_read_their_own_rows_with_complementary_factors() {
    let mut lists = DrawLists::new();
    lists.gbuffer.push(lod_command(1, 0.0, None));
    lists.unlit.push(lod_command(2, 0.0, None));
    lists
        .unlit
        .push(lod_command(4, 0.0, Some(InstanceRange { first: 9, count: 2 })));
    lists.lit.push(lod_command(3, 0.25, None));
    lists.lit.push(lod_command(3, -0.25, None));
    lists.push_authored(authored_command(5, MaterialPassPhase::Opaque));
    lists.push_authored(authored_command(6, MaterialPassPhase::Transparent));
    lists.push_authored(authored_command(7, MaterialPassPhase::Transparent));

    let mut instances = InstanceBuffer::new();
    lists.rebuild_instance_buffer(&mut instances);
    let rows: Vec<(u32, f32)> = instances
        .data()
        .iter()
        .map(|row| (row.entity_index, row.crossfade_factor))
        .collect();
    assert_eq!(
        rows,
        [(1, 0.0), (2, 0.0), (5, 0.0), (6, 0.0), (7, 0.0), (3, 0.25), (3, -0.25)]
    );
    assert_eq!(lists.gbuffer[0].instance_range(), 0..1);
    assert_eq!(lists.unlit[0].instance_range(), 1..2);
    assert_eq!(lists.unlit[1].instance_range(), 9..11, "a static draw keeps its batch");
    assert_eq!(lists.lit[0].instance_range(), 5..6);
    assert_eq!(lists.lit[1].instance_range(), 6..7);

    let mut indirect = IndirectDrawBuffer::new();
    lists.rebuild_indirect_draws(&mut indirect);
    let first_instances: Vec<u32> = indirect.args().iter().map(|args| args.first_instance).collect();
    assert_eq!(first_instances, [0, 1, 5, 6, 2, 3, 4]);
}

#[test]
fn authored_draws_route_sort_and_join_the_instance_buffer() {
    let mut lists = DrawLists::new();
    lists.push_authored(authored_command(8, MaterialPassPhase::Opaque));
    lists.push_authored(authored_command(5, MaterialPassPhase::Transparent));
    lists.push_authored(authored_command(2, MaterialPassPhase::Transparent));
    lists.sort();

    assert_eq!(lists.authored_opaque[0].entity_index, 8);
    assert_eq!(
        lists
            .authored_transparent
            .iter()
            .map(|command| command.entity_index)
            .collect::<Vec<_>>(),
        [2, 5]
    );

    let mut instances = InstanceBuffer::with_capacity(1);
    lists.rebuild_instance_buffer(&mut instances);
    assert_eq!(instances.len(), 3);
    assert_eq!(instances.data()[0].entity_index, 8);
    assert_eq!(instances.data()[1].entity_index, 2);
    assert_eq!(instances.data()[2].entity_index, 5);

    lists.clear();
    assert!(lists.authored_opaque.is_empty());
    assert!(lists.authored_transparent.is_empty());
}

#[test]
fn static_commands_keep_their_range_out_of_frame_buffers() {
    let command = |instances| DrawCommand {
        entity_index: 7,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: GpuMesh {
            vertex_buffer: GpuBufferId::PLACEHOLDER,
            index_buffer: GpuBufferId::PLACEHOLDER,
            vertex_count: 3,
            index_count: 3,
            vertex_format: acacia_mesh::MeshVertexAttributes::Position,
            has_lightmap_uvs: false,
        },
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_groups: MaterialPassBindGroups::for_passes(
            MaterialPassMask::FORWARD,
            GpuBindGroupId::PLACEHOLDER,
        ),
        model_bind_group: GpuBindGroupId::PLACEHOLDER,
        previous_vertex_buffer: None,
        moving: false,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: MaterialPipelineKind::Unlit,
        material_passes: MaterialPassMask::FORWARD,
        casts_shadows: true,
        indirect_args_offset: Some(99),
        sort_key: SortKey::default(),
        crossfade: false,
        double_sided: false,
        instances,
        lod_fade: 0.0,
        instance_row: 0,
    };
    let mut lists = DrawLists::new();
    lists.unlit.push(command(Some(InstanceRange { first: 4, count: 3 })));
    // The same entity can also own a conventional renderer; only it contributes
    // to the per-frame buffers and the entity's indirect offset.
    lists.unlit.push(command(None));
    let mut instances = InstanceBuffer::new();
    lists.rebuild_instance_buffer(&mut instances);
    assert_eq!(instances.len(), 1);
    assert_eq!(instances.data()[0].entity_index, 7);
    let mut indirect = IndirectDrawBuffer::new();
    lists.rebuild_indirect_draws(&mut indirect);
    assert_eq!(indirect.args().len(), 1);
    assert_eq!(lists.unlit[0].indirect_args_offset, None);
    assert_eq!(lists.unlit[1].indirect_args_offset, Some(0));
    assert_eq!(lists.unlit[0].instance_range(), 4..7);
    assert_eq!(lists.unlit[1].instance_range(), 0..1);
}
