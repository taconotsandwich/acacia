use super::*;
use acacia_core::engine::EntityBits;

#[test]
fn push_buckets_and_batch_keys_filter_invalid_and_order_distinct_meshes() {
    use crate::opaque_batches::builder::{push_authored_bucket, push_builtin_bucket};

    let mesh_a = GpuMesh {
        vertex_buffer: dummy_buf(10),
        index_buffer: dummy_buf(20),
        vertex_count: 4,
        index_count: 6,
        vertex_format: MeshVertexAttributes::Position,
        has_lightmap_uvs: false,
    };
    let make_cmd = |passes, bind_groups, crossfade, instances| DrawCommand {
        entity_index: 1,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: mesh_a.clone(),
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_groups: bind_groups,
        slot: 0,
        previous_vertex_buffer: None,
        moving: false,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: MaterialPipelineKind::Lit,
        shader: crate::draw::DrawShader::Builtin,
        material_passes: passes,
        shadow_casting_mode: acacia_core::ShadowCastingMode::Off,
        sort_key: SortKey::default(),
        crossfade,
        double_sided: false,
        instances,
        lod_fade: 0.0,
    };

    let mut pool = MeshPool::new();
    let buffers = BufferStore::new();
    let gi = HashMap::new();
    let mut out = Vec::new();
    let cmds = vec![
        // Transparent command must be skipped.
        make_cmd(
            MaterialPassMask::FORWARD.union(MaterialPassMask::TRANSPARENT),
            MaterialPassBindGroups::for_passes(MaterialPassMask::FORWARD, dummy_bg(1)),
            false,
            None,
        ),
        // Command missing required pass must be skipped.
        make_cmd(
            MaterialPassMask::GBUFFER,
            MaterialPassBindGroups::for_passes(MaterialPassMask::GBUFFER, dummy_bg(1)),
            false,
            None,
        ),
        // Command with missing bind group for required pass must be skipped.
        make_cmd(
            MaterialPassMask::FORWARD,
            MaterialPassBindGroups::for_passes(MaterialPassMask::GBUFFER, dummy_bg(1)),
            false,
            None,
        ),
        // Valid static batch with crossfade=true must keep crossfade=false in pipeline spec.
        make_cmd(
            MaterialPassMask::FORWARD,
            MaterialPassBindGroups::for_passes(MaterialPassMask::FORWARD, dummy_bg(1)),
            true,
            Some(InstanceRange { first: 2, count: 2 }),
        ),
    ];
    push_builtin_bucket(
        &cmds,
        OpaqueBucket::Lit,
        MaterialPassMask::FORWARD,
        &gi,
        &mut pool,
        &buffers,
        &mut out,
    );
    push_builtin_bucket(
        &cmds,
        OpaqueBucket::AuthoredOpaque,
        MaterialPassMask::FORWARD,
        &gi,
        &mut pool,
        &buffers,
        &mut out,
    );
    assert_eq!(out.len(), 1);
    assert_eq!(
        out[0].pipeline,
        BatchPipelineSpec::Lit {
            alpha: AlphaVariant::Opaque,
            crossfade: false,
        }
    );

    let authored = vec![AuthoredDrawCommand {
        entity: acacia_core::Entity::new(2, 0),
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: mesh_a,
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_group: dummy_bg(2),
        slot: 4,
        pipelines: Arc::from([]),
        tag: MaterialPassTag::OPAQUE,
        sort_key: SortKey::default(),
        crossfade: false,
        instances: None,
    }];
    push_authored_bucket(&authored, &mut pool, &buffers, &mut out);
    assert_eq!(out.len(), 1);

    let pbr = BatchPipelineSpec::Pbr {
        crossfade: false,
        double_sided: false,
        shader: crate::draw::DrawShader::Builtin,
    };
    let diff_meshes = vec![
        OpaqueSourceEntry {
            index_count: 12,
            ..entry(OpaqueBucket::GBuffer, pbr.clone(), 1, MeshRef(1, 2, 0, 0, 0), 0, 0)
        },
        entry(OpaqueBucket::GBuffer, pbr.clone(), 1, MeshRef(1, 2, 0, 0, 1), 1, 1),
        entry(OpaqueBucket::GBuffer, pbr.clone(), 1, MeshRef(1, 2, 0, 3, 0), 2, 2),
        entry(OpaqueBucket::GBuffer, pbr, 1, MeshRef(1, 2, 0, 0, 0), 3, 3),
    ];
    let plan = build_opaque_batch_plan(diff_meshes, vec![0xF], true, 256);
    assert_eq!(plan.batches().len(), 4);
    assert_eq!(plan.batches()[0].index_count, 12);
    assert_eq!(plan.batches()[1].index_count, 36);
    assert_eq!(plan.batches()[2].base_vertex, 1);
    assert_eq!(plan.batches()[3].first_index, 3);
}

#[test]
fn gpu_culled_batch_plan_packs_frustum_planes_and_layers() {
    use crate::opaque_batches::CompactCullMode;
    use crate::opaque_batches::builder::{build_gpu_culled_batch_plan, frustum_planes_from_frustum};
    use crate::opaque_batches::compact::{compact_buffer_sizes, compact_params, ensure_gpu_cull_pass};

    let frustum = acacia_render3d::Camera3D::default().frustum(&acacia_ecs::WorldTransform3D::identity());
    let planes = frustum_planes_from_frustum(&frustum);
    for (gpu_plane, cpu_plane) in planes.iter().zip(acacia_core::engine::frustum_planes(&frustum)) {
        assert_eq!(
            *gpu_plane,
            [cpu_plane.normal.x, cpu_plane.normal.y, cpu_plane.normal.z, cpu_plane.d]
        );
    }

    let unlit = BatchPipelineSpec::Unlit {
        alpha: AlphaVariant::Opaque,
        double_sided: false,
        shader: crate::draw::DrawShader::Builtin,
    };
    let plan = build_gpu_culled_batch_plan(
        vec![entry(OpaqueBucket::Unlit, unlit, 1, MeshRef(1, 2, 0, 0, 0), 3, 10)],
        planes,
        0b1010,
        false,
        256,
    );
    assert!(plan.is_frustum_culled());
    assert_eq!(
        plan.cull_mode(),
        CompactCullMode::FrustumAndLayer {
            frustum_planes: planes,
            culling_mask: 0b1010,
        }
    );
    assert_eq!(plan.batches().len(), 1);
    assert_eq!(plan.indirect_templates().len(), 1);
    assert_eq!(plan.item_count(), 1);

    let params = compact_params(&plan);
    assert_eq!(params.cull_mode, 1);
    assert_eq!(params.view_count, 1);
    assert_eq!(params.culling_mask, 0b1010);
    assert_eq!(&params.frustum_planes[..6], &planes);
    assert_eq!(params.item_count, 1);
    assert_eq!(params.visibility_word_count, 0);
    assert_eq!(params.items_word_offset, 1);

    let (indirect_bytes, compacted_bytes) = compact_buffer_sizes(&plan);
    assert_eq!(
        indirect_bytes,
        std::mem::size_of::<acacia_render3d::DrawIndexedIndirectArgs>() as u64
    );
    assert_eq!(
        compacted_bytes,
        16 * std::mem::size_of::<acacia_render3d::InstanceData>() as u64
    );

    let mut world = World::new();
    world.insert_resource(plan);
    let mut graph = acacia_render::engine::RhiRenderGraph::new(64, 64);
    ensure_gpu_cull_pass(&mut graph, &world);
    assert!(graph.has_resource(crate::opaque_batches::OPAQUE_INDIRECT_ARGS_BUFFER));
    let pass_count = graph.pass_count();
    ensure_gpu_cull_pass(&mut graph, &world);
    assert_eq!(graph.pass_count(), pass_count, "ensure_gpu_cull_pass is idempotent");
}

#[test]
fn probe_capture_preserves_main_view_opaque_batches_and_visibility() {
    use crate::systems::with_probe_capture_state;
    use acacia_render3d::VisibilityBitset3D;

    let pbr = BatchPipelineSpec::Pbr {
        crossfade: false,
        double_sided: false,
        shader: crate::draw::DrawShader::Builtin,
    };
    let main_plan = build_opaque_batch_plan(
        vec![entry(
            OpaqueBucket::GBuffer,
            pbr.clone(),
            1,
            MeshRef(1, 2, 0, 0, 0),
            0,
            5,
        )],
        vec![1 << 5],
        true,
        256,
    );
    let mut vis = VisibilityBitset3D::new();
    vis.set(5, true);

    let mut world = World::new();
    world.insert_resource(main_plan);
    world.insert_resource(vis);

    with_probe_capture_state(&mut world, |world| {
        assert!(world.resource::<OpaqueBatches>().is_empty());
        assert!(!world.resource::<VisibilityBitset3D>().test(5));
        let capture_plan = crate::opaque_batches::builder::build_gpu_culled_batch_plan(
            vec![entry(OpaqueBucket::GBuffer, pbr, 1, MeshRef(1, 2, 0, 0, 0), 0, 1)],
            [[0.0; 4]; 6],
            2,
            true,
            256,
        );
        world.insert_resource(capture_plan);
        assert!(world.resource::<OpaqueBatches>().is_frustum_culled());
    });

    assert!(!world.resource::<OpaqueBatches>().is_empty());
    assert!(!world.resource::<OpaqueBatches>().is_frustum_culled());
    assert_eq!(world.resource::<OpaqueBatches>().batches().len(), 1);
    assert!(world.resource::<VisibilityBitset3D>().test(5));
}
