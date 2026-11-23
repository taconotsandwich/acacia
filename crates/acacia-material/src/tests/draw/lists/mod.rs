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
        shader: crate::draw::DrawShader::Builtin,
        material_passes: passes,
        shadow_casting_mode: acacia_core::ShadowCastingMode::On,
        sort_key: SortKey::encode(0, 0, 0, entity_index),
        crossfade: false,
        double_sided: false,
        instances: None,
        pipeline_override: None,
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
fn transparent_lists_keep_collection_order_for_gpu_sort() {
    let mut lists = DrawLists::new();
    lists.unlit.push(DrawCommand {
        sort_key: SortKey::encode(0, 10, 0, 1),
        ..command(1, 0, MaterialPassMask::FORWARD)
    });
    lists.unlit.push(DrawCommand {
        sort_key: SortKey::encode(0, 2, 0, 2),
        ..command(2, 1, MaterialPassMask::FORWARD)
    });
    lists.transparent.push(DrawCommand {
        sort_key: SortKey::encode(0, 10, 0, 1),
        ..command(1, 2, MaterialPassMask::TRANSPARENT)
    });
    lists.transparent.push(DrawCommand {
        sort_key: SortKey::encode(0, 2, 0, 2),
        ..command(2, 3, MaterialPassMask::TRANSPARENT)
    });

    assert_eq!(lists.unlit[0].entity_index, 1);
    assert_eq!(lists.unlit[1].entity_index, 2);
    assert_eq!(lists.transparent[0].entity_index, 1);
    assert_eq!(lists.transparent[1].entity_index, 2);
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

fn authored_command(entity_index: u32, tag: MaterialPassTag) -> AuthoredDrawCommand {
    AuthoredDrawCommand {
        entity: Entity::new(entity_index, 0),
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: gpu_mesh(),
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_group: GpuBindGroupId::PLACEHOLDER,
        slot: entity_index * 2,
        pipelines: Arc::from([GpuRenderPipelineId::PLACEHOLDER]),
        tag,
        sort_key: SortKey::encode(0, entity_index as u16, 0, entity_index),
        crossfade: false,
        instances: None,
    }
}

fn lod_command(entity_index: u32, slot: u32, lod_fade: f32, instances: Option<InstanceRange>) -> DrawCommand {
    DrawCommand {
        pipeline_kind: MaterialPipelineKind::Lit,
        shader: crate::draw::DrawShader::Builtin,
        crossfade: lod_fade != 0.0,
        instances,
        pipeline_override: None,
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
    lists.push_authored(authored_command(5, MaterialPassTag::OPAQUE));
    lists.push_authored(authored_command(6, MaterialPassTag::TRANSPARENT));
    lists.push_authored(authored_command(7, MaterialPassTag::TRANSPARENT));

    assert_eq!(lists.gbuffer[0].instance_range(), 0..1);
    assert_eq!(lists.unlit[0].instance_range(), 1..2);
    assert_eq!(lists.unlit[1].instance_range(), 9..11, "a static draw keeps its batch");
    assert_eq!(lists.lit[0].instance_range(), 5..6);
    assert_eq!(lists.lit[1].instance_range(), 6..7);
}

#[test]
fn authored_draws_route_to_opaque_and_transparent_in_collection_order() {
    let mut lists = DrawLists::new();
    lists.push_authored(authored_command(8, MaterialPassTag::OPAQUE));
    lists.push_authored(authored_command(5, MaterialPassTag::TRANSPARENT));
    lists.push_authored(authored_command(2, MaterialPassTag::TRANSPARENT));

    assert_eq!(lists.authored_opaque[0].entity.index(), 8);
    assert_eq!(
        lists
            .authored_transparent
            .iter()
            .map(|command| command.entity.index())
            .collect::<Vec<_>>(),
        [5, 2],
        "transparent draws keep collection order because sorting runs on the GPU"
    );

    assert_eq!(lists.authored_transparent[1].instance_range(), 4..5);

    lists.clear();
    assert!(lists.authored_opaque.is_empty());
    assert!(lists.authored_transparent.is_empty());
}

#[test]
fn authored_draws_of_other_tags_are_skipped() {
    let mut lists = DrawLists::new();
    for tag in [
        MaterialPassTag::SHADOW,
        MaterialPassTag::DEPTH_ONLY,
        MaterialPassTag::UI,
        MaterialPassTag::new("outline"),
    ] {
        lists.push_authored(authored_command(3, tag));
    }

    assert!(lists.authored_opaque.is_empty());
    assert!(lists.authored_transparent.is_empty());
}

#[test]
fn static_commands_expose_their_range_and_entity_draws_their_slot() {
    let mut lists = DrawLists::new();
    lists.unlit.push(DrawCommand {
        instances: Some(InstanceRange { first: 4, count: 3 }),
        ..command(7, 0, MaterialPassMask::FORWARD)
    });
    lists.unlit.push(command(7, 9, MaterialPassMask::FORWARD));
    assert_eq!(lists.unlit[0].instance_range(), 4..7);
    assert_eq!(lists.unlit[1].instance_range(), 9..10);
}
