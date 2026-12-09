use super::*;
use acacia_render3d::InstanceTable;

#[test]
fn draw_lists_clear() {
    let mut lists = DrawLists::new();
    assert!(lists.unlit.is_empty());
    assert!(lists.lit.is_empty());
    assert!(lists.gbuffer.is_empty());
    lists.clear();
    assert!(lists.unlit.is_empty());
}

fn gpu_mesh() -> GpuMesh {
    GpuMesh {
        vertex_buffer: GpuBufferId::PLACEHOLDER,
        index_buffer: GpuBufferId::PLACEHOLDER,
        vertex_count: 3,
        index_count: 3,
        vertex_format: acacia_mesh::MeshVertexAttributes::Position,
        has_lightmap_uvs: false,
    }
}

fn command(entity_index: u32, slot: u32, passes: MaterialPassMask) -> DrawCommand {
    DrawCommand {
        entity_index,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: gpu_mesh(),
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_groups: MaterialPassBindGroups::for_passes(passes, GpuBindGroupId::PLACEHOLDER),
        slot,
        previous_vertex_buffer: None,
        moving: false,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: MaterialPipelineKind::Unlit,
        material_passes: passes,
        casts_shadows: true,
        indirect_args_offset: None,
        sort_key: SortKey::encode(0, 0, 0, entity_index),
        crossfade: false,
        double_sided: false,
        instances: None,
        lod_fade: 0.0,
    }
}

#[test]
fn draw_command_prefers_vertex_buffer_override() {
    let override_buffer = GpuBufferId::from_bits(1 << 32).unwrap();
    let cmd = DrawCommand {
        vertex_buffer_override: Some(override_buffer),
        ..command(0, 0, MaterialPassMask::FORWARD)
    };

    assert_eq!(cmd.vertex_buffer(), override_buffer);
    assert_eq!(
        cmd.material_bind_group_for(MaterialPassMask::FORWARD),
        Some(GpuBindGroupId::PLACEHOLDER)
    );
    assert_eq!(cmd.material_bind_group_for(MaterialPassMask::GBUFFER), None);
}

#[test]
fn indirect_draws_start_at_each_entity_slot() {
    let mut lists = DrawLists::new();
    lists.unlit.push(command(7, 12, MaterialPassMask::FORWARD));
    lists.gbuffer.push(DrawCommand {
        pipeline_kind: MaterialPipelineKind::Pbr,
        ..command(3, 5, MaterialPassMask::GBUFFER)
    });

    let mut indirect = IndirectDrawBuffer::new();
    lists.rebuild_indirect_draws(&mut indirect);
    assert_eq!(indirect.args()[0].first_instance, 5, "the G-buffer draws first");
    assert_eq!(indirect.args()[1].first_instance, 12);
    assert_eq!(lists.gbuffer[0].instance_range(), 5..6);
    assert_eq!(lists.unlit[0].instance_range(), 12..13);
}

#[test]
fn gi_rows_follow_the_selected_mesh_into_the_table() {
    let mut table = InstanceTable::new();
    let first = table.allocate_range(2).first;
    let mut lists = DrawLists::new();
    lists.gbuffer.push(command(3, first, MaterialPassMask::GBUFFER));
    lists.unlit.push(command(7, first + 1, MaterialPassMask::FORWARD));
    let rows = [(3, u32::MAX), (7, 0x1234_5678)].into_iter().collect();

    lists.gbuffer[0].gpu_mesh.has_lightmap_uvs = true;
    lists.apply_gi_indices(&mut table, &rows);
    assert_eq!(table.record(first).gi_index, u32::MAX);
    assert_eq!(
        table.record(first + 1).gi_index,
        0,
        "a mesh without UV1 has no baked row"
    );

    lists.gbuffer[0].gpu_mesh.has_lightmap_uvs = false;
    lists.apply_gi_indices(&mut table, &rows);
    assert_eq!(
        table.record(first).gi_index,
        0,
        "a selected LOD without UV1 loses its baked row"
    );
}

fn authored_command(entity_index: u32, phase: MaterialPassPhase) -> AuthoredDrawCommand {
    AuthoredDrawCommand {
        entity_index,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: gpu_mesh(),
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_group: GpuBindGroupId::PLACEHOLDER,
        slot: entity_index * 2,
        pipelines: Arc::from([GpuRenderPipelineId::PLACEHOLDER]),
        phase,
        indirect_args_offset: None,
        sort_key: SortKey::encode(0, entity_index as u16, 0, entity_index),
        crossfade: false,
    }
}

fn lod_command(entity_index: u32, slot: u32, lod_fade: f32, instances: Option<InstanceRange>) -> DrawCommand {
    DrawCommand {
        pipeline_kind: MaterialPipelineKind::Lit,
        crossfade: lod_fade != 0.0,
        instances,
        lod_fade,
        ..command(entity_index, slot, MaterialPassMask::FORWARD)
    }
}

/// The two draws of a crossfading entity each read their own instance table
/// slot (primary for outgoing, secondary for incoming), both directly and
/// through their indirect arguments.
#[test]
fn crossfading_draws_read_their_own_rows_with_complementary_factors() {
    let mut lists = DrawLists::new();
    lists.gbuffer.push(lod_command(1, 0, 0.0, None));
    lists.unlit.push(lod_command(2, 1, 0.0, None));
    lists
        .unlit
        .push(lod_command(4, 9, 0.0, Some(InstanceRange { first: 9, count: 2 })));
    lists.lit.push(lod_command(3, 5, 0.25, None));
    lists.lit.push(lod_command(3, 6, -0.25, None));
    lists.push_authored(authored_command(5, MaterialPassPhase::Opaque));
    lists.push_authored(authored_command(6, MaterialPassPhase::Transparent));
    lists.push_authored(authored_command(7, MaterialPassPhase::Transparent));

    assert_eq!(lists.gbuffer[0].instance_range(), 0..1);
    assert_eq!(lists.unlit[0].instance_range(), 1..2);
    assert_eq!(lists.unlit[1].instance_range(), 9..11, "a static draw keeps its batch");
    assert_eq!(lists.lit[0].instance_range(), 5..6);
    assert_eq!(lists.lit[1].instance_range(), 6..7);

    let mut indirect = IndirectDrawBuffer::new();
    lists.rebuild_indirect_draws(&mut indirect);
    let first_instances: Vec<u32> = indirect.args().iter().map(|args| args.first_instance).collect();
    assert_eq!(first_instances, [0, 1, 5, 6, 10, 12, 14]);
}

#[test]
fn authored_draws_route_sort_and_draw_their_slots() {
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

    let mut indirect = IndirectDrawBuffer::new();
    lists.rebuild_indirect_draws(&mut indirect);
    let first_instances: Vec<_> = indirect.args().iter().map(|args| args.first_instance).collect();
    assert_eq!(first_instances, [16, 4, 10]);
    assert_eq!(lists.authored_transparent[1].instance_range(), 10..11);

    lists.clear();
    assert!(lists.authored_opaque.is_empty());
    assert!(lists.authored_transparent.is_empty());
}

#[test]
fn static_commands_draw_their_range_without_indirect_arguments() {
    let mut lists = DrawLists::new();
    lists.unlit.push(DrawCommand {
        indirect_args_offset: Some(99),
        instances: Some(InstanceRange { first: 4, count: 3 }),
        ..command(7, 0, MaterialPassMask::FORWARD)
    });
    // The same entity can also own a conventional renderer; only it draws
    // indirectly, from its own slot.
    lists.unlit.push(command(7, 9, MaterialPassMask::FORWARD));
    let mut indirect = IndirectDrawBuffer::new();
    lists.rebuild_indirect_draws(&mut indirect);
    assert_eq!(indirect.args().len(), 1);
    assert_eq!(lists.unlit[0].indirect_args_offset, None);
    assert_eq!(lists.unlit[1].indirect_args_offset, Some(0));
    assert_eq!(lists.unlit[0].instance_range(), 4..7);
    assert_eq!(lists.unlit[1].instance_range(), 9..10);
}
