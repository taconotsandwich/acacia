use std::collections::HashMap;
use std::sync::Arc;

mod hiz;

use acacia_core::{AssetId, MaterialPipelineKind};
use acacia_ecs::World;
use acacia_gpu::{BufferStore, GpuBindGroupId, GpuBufferId, GpuRenderPipelineId};
use acacia_mesh::MeshVertexAttributes;
use acacia_render::material::MaterialPassPhase;
use acacia_render3d::{GpuMesh, InstanceRange, MaterialId, MeshPool};
use acacia_rhi::Handle;
use glam::{Mat4, Vec3};

use crate::draw::{AuthoredDrawCommand, DrawCommand, MaterialPassBindGroups};
use crate::material::{AlphaMode, MaterialPassMask};
use crate::opaque_batches::builder::{
    OpaqueSourceEntry, build_opaque_batch_plan, build_opaque_batches, instance_slice_alignment, resolved_gi_override,
    visibility_words_from_bitset,
};
use crate::opaque_batches::compact::{
    CompactParamsGpu, MAX_COMPACT_CULL_PLANES, compact_buffer_sizes, compact_params, compact_workgroup_count,
};
use crate::opaque_batches::draw::{OpaqueDrawTarget, drive_opaque_buckets, slice_binding_range};
use crate::opaque_batches::{
    ALWAYS_VISIBLE_SENTINEL, AlphaVariant, BatchPipelineSpec, DrawRun, KEEP_GI_SENTINEL, OpaqueBatch, OpaqueBatches,
    OpaqueBucket, OpaqueCompactionFeature,
};
use crate::sort_key::SortKey;

fn dummy_bg(id: u32) -> GpuBindGroupId {
    Handle::from_parts(id, 1).unwrap()
}

fn dummy_buf(id: u32) -> GpuBufferId {
    Handle::from_parts(id, 1).unwrap()
}

struct MeshRef(u32, u32, u8, u32, i32);

fn entry(
    bucket: OpaqueBucket,
    pipeline: BatchPipelineSpec,
    mat: u32,
    mesh: MeshRef,
    slot: u32,
    entity_index: u32,
) -> OpaqueSourceEntry {
    OpaqueSourceEntry {
        bucket,
        pipeline,
        deformed: false,
        material_bind_group: dummy_bg(mat),
        mesh_kind: mesh.2,
        vertex_buffer: dummy_buf(mesh.0),
        index_buffer: dummy_buf(mesh.1),
        first_index: mesh.3,
        base_vertex: mesh.4,
        index_count: 36,
        table_slot: slot,
        instance_count: 1,
        visibility_index: entity_index,
        gi_override: 0,
    }
}

#[test]
fn instance_slice_alignment_aligns_176_byte_stride_to_hardware_min() {
    assert_eq!(instance_slice_alignment(256), 16);
    assert_eq!(instance_slice_alignment(512), 32);
    assert_eq!(instance_slice_alignment(32), 2);
    assert_eq!(instance_slice_alignment(16), 1);
    assert_eq!(instance_slice_alignment(1), 1);
}

#[test]
fn visibility_words_from_bitset_preserves_low_then_high_u32_words() {
    let words = visibility_words_from_bitset(&[0x0000_0005_0000_0003u64, 0x8000_0000_0000_0001u64]);
    assert_eq!(words, vec![3, 5, 1, 0x8000_0000]);
}

#[test]
fn resolved_gi_override_requires_lightmap_uvs_and_known_entity() {
    let gi = HashMap::from([(7u32, 12u32)]);
    assert_eq!(resolved_gi_override(true, 7, Some(&gi)), 12);
    assert_eq!(resolved_gi_override(false, 7, Some(&gi)), 0);
    assert_eq!(resolved_gi_override(true, 9, Some(&gi)), 0);
    assert_eq!(resolved_gi_override(true, 7, None), 0);
}

#[test]
fn plan_merges_shared_batches_groups_multi_draw_runs_and_orders_pooled_before_overrides() {
    let pbr = BatchPipelineSpec::Pbr {
        crossfade: false,
        double_sided: false,
    };
    let sources = vec![
        // Override mesh (mesh_kind = 1) even if inserted first, sorts after pooled meshes.
        entry(OpaqueBucket::GBuffer, pbr.clone(), 10, MeshRef(99, 2, 1, 0, 0), 4, 40),
        // Two entities sharing pooled mesh A (first_index=0, base_vertex=0).
        entry(OpaqueBucket::GBuffer, pbr.clone(), 10, MeshRef(1, 2, 0, 0, 0), 1, 10),
        entry(OpaqueBucket::GBuffer, pbr.clone(), 10, MeshRef(1, 2, 0, 0, 0), 2, 20),
        // Another entity using pooled mesh B (first_index=36, base_vertex=24) with same pipeline + material.
        entry(OpaqueBucket::GBuffer, pbr.clone(), 10, MeshRef(1, 2, 0, 36, 24), 3, 30),
        // Zero-instance entry must be ignored.
        OpaqueSourceEntry {
            instance_count: 0,
            ..entry(OpaqueBucket::GBuffer, pbr, 10, MeshRef(1, 2, 0, 0, 0), 9, 90)
        },
    ];

    let plan = build_opaque_batch_plan(sources, vec![0xFFFF_FFFF], true, 256);
    assert_eq!(plan.batches().len(), 3);
    assert_eq!(plan.item_count(), 4);
    assert_eq!(plan.total_compacted_slots(), 4);

    let runs = plan.runs_for(OpaqueBucket::GBuffer);
    // Pooled mesh A and pooled mesh B share (pipeline, material, pool vb, pool ib) -> 1 multi-draw run of 2 batches!
    // Override mesh has distinct vertex_buffer -> 2nd run of 1 batch.
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].first_batch, 0);
    assert_eq!(runs[0].batch_count, 2);
    assert_eq!(runs[1].first_batch, 2);
    assert_eq!(runs[1].batch_count, 1);

    let indirect = plan.indirect_templates();
    assert_eq!(indirect[0].first_index, 0);
    assert_eq!(indirect[0].base_vertex, 0);
    assert_eq!(indirect[0].first_instance, 0);
    assert_eq!(indirect[1].first_index, 36);
    assert_eq!(indirect[1].base_vertex, 24);
    assert_eq!(indirect[1].first_instance, 2);
    assert_eq!(indirect[2].first_instance, 3);
}

#[test]
fn plan_aligns_compacted_slices_and_zeros_first_instance_when_feature_unsupported() {
    let unlit = BatchPipelineSpec::Unlit {
        alpha: AlphaVariant::Opaque,
        double_sided: false,
    };
    let sources = vec![
        entry(OpaqueBucket::Unlit, unlit.clone(), 1, MeshRef(1, 2, 0, 0, 0), 0, 1),
        entry(OpaqueBucket::Unlit, unlit, 1, MeshRef(1, 2, 0, 36, 24), 1, 2),
    ];

    let plan = build_opaque_batch_plan(sources, vec![0b11], false, 256);
    assert!(!plan.supports_indirect_first_instance());
    assert_eq!(plan.batches()[0].compact_offset, 0);
    assert_eq!(plan.batches()[0].max_instances, 16);
    assert_eq!(plan.batches()[1].compact_offset, 16);
    assert_eq!(plan.batches()[1].max_instances, 16);
    assert_eq!(plan.total_compacted_slots(), 32);
    assert_eq!(plan.indirect_templates()[0].first_instance, 0);
    assert_eq!(plan.indirect_templates()[1].first_instance, 0);
}

#[test]
fn plan_expands_static_batches_and_preserves_authored_and_crossfade_buckets() {
    let pbr_xfade = BatchPipelineSpec::Pbr {
        crossfade: true,
        double_sided: false,
    };
    let pbr = BatchPipelineSpec::Pbr {
        crossfade: false,
        double_sided: false,
    };
    let authored = BatchPipelineSpec::Authored {
        pipelines: Arc::from([GpuRenderPipelineId::from_parts(5, 1).unwrap()]),
    };

    let mut static_entry = entry(OpaqueBucket::GBuffer, pbr, 20, MeshRef(1, 2, 0, 0, 0), 50, 999);
    static_entry.instance_count = 3;
    static_entry.visibility_index = ALWAYS_VISIBLE_SENTINEL;
    static_entry.gi_override = KEEP_GI_SENTINEL;

    let sources = vec![
        static_entry,
        entry(OpaqueBucket::GBuffer, pbr_xfade, 20, MeshRef(1, 2, 0, 0, 0), 10, 100),
        entry(
            OpaqueBucket::AuthoredOpaque,
            authored,
            30,
            MeshRef(1, 2, 0, 0, 0),
            11,
            101,
        ),
    ];

    let plan = build_opaque_batch_plan(sources, vec![0], true, 256);
    assert_eq!(plan.item_count(), 5);
    assert_eq!(plan.batches().len(), 3);
    assert_eq!(plan.runs_for(OpaqueBucket::GBuffer).len(), 2);
    assert_eq!(plan.runs_for(OpaqueBucket::AuthoredOpaque).len(), 1);
    let words = plan.compact_input_words();
    let base = plan.items_word_offset() as usize;
    assert_eq!(
        &words[base..base + 4],
        &[50, 0, ALWAYS_VISIBLE_SENTINEL, KEEP_GI_SENTINEL]
    );
    assert_eq!(
        &words[base + 4..base + 8],
        &[51, 0, ALWAYS_VISIBLE_SENTINEL, KEEP_GI_SENTINEL]
    );
    assert_eq!(
        &words[base + 8..base + 12],
        &[52, 0, ALWAYS_VISIBLE_SENTINEL, KEEP_GI_SENTINEL]
    );
}

#[test]
fn build_opaque_batches_clears_when_headless() {
    let mut headless = World::new();
    let pbr = BatchPipelineSpec::Pbr {
        crossfade: false,
        double_sided: false,
    };
    let plan = build_opaque_batch_plan(
        vec![entry(OpaqueBucket::GBuffer, pbr, 1, MeshRef(1, 2, 0, 0, 0), 0, 0)],
        vec![1],
        true,
        256,
    );
    assert!(!plan.is_empty());
    headless.insert_resource(plan);
    build_opaque_batches(&mut headless);
    assert!(headless.resource::<OpaqueBatches>().is_empty());
}

#[test]
fn alpha_variant_and_pipeline_spec_ordering_cover_all_variants() {
    assert_eq!(AlphaVariant::from(AlphaMode::Opaque), AlphaVariant::Opaque);
    assert_eq!(AlphaVariant::from(AlphaMode::Cutoff(0.25)), AlphaVariant::Cutoff);
    assert_eq!(AlphaVariant::from(AlphaMode::Blend), AlphaVariant::Blend);

    let pbr = BatchPipelineSpec::Pbr {
        crossfade: false,
        double_sided: true,
    };
    let unlit = BatchPipelineSpec::Unlit {
        alpha: AlphaVariant::Blend,
        double_sided: false,
    };
    let lit = BatchPipelineSpec::Lit {
        alpha: AlphaVariant::Cutoff,
        crossfade: true,
    };
    let stylized = BatchPipelineSpec::Stylized {
        alpha: AlphaVariant::Opaque,
        crossfade: false,
    };
    let auth_a = BatchPipelineSpec::Authored {
        pipelines: Arc::from([GpuRenderPipelineId::from_parts(1, 1).unwrap()]),
    };
    let auth_b = BatchPipelineSpec::Authored {
        pipelines: Arc::from([GpuRenderPipelineId::from_parts(2, 1).unwrap()]),
    };
    let mut specs = vec![
        auth_b.clone(),
        stylized.clone(),
        lit.clone(),
        unlit.clone(),
        pbr.clone(),
        auth_a.clone(),
    ];
    specs.sort();
    assert_eq!(specs, vec![pbr, unlit, lit, stylized, auth_a, auth_b]);
}

#[test]
fn build_draw_runs_splits_when_any_run_key_differs_and_clear_resets() {
    let pbr = BatchPipelineSpec::Pbr {
        crossfade: false,
        double_sided: false,
    };
    let pbr_xf = BatchPipelineSpec::Pbr {
        crossfade: true,
        double_sided: false,
    };
    let sources = vec![
        entry(OpaqueBucket::GBuffer, pbr.clone(), 1, MeshRef(1, 2, 0, 0, 0), 0, 0),
        entry(OpaqueBucket::GBuffer, pbr.clone(), 1, MeshRef(1, 3, 0, 0, 0), 1, 1),
        entry(OpaqueBucket::GBuffer, pbr.clone(), 1, MeshRef(4, 2, 0, 0, 0), 2, 2),
        entry(OpaqueBucket::GBuffer, pbr.clone(), 2, MeshRef(1, 2, 0, 0, 0), 3, 3),
        entry(OpaqueBucket::GBuffer, pbr_xf, 1, MeshRef(1, 2, 0, 0, 0), 4, 4),
        entry(OpaqueBucket::ForwardPbr, pbr, 1, MeshRef(1, 2, 0, 0, 0), 5, 5),
    ];
    let mut plan = build_opaque_batch_plan(sources, vec![0x3F], true, 256);
    assert_eq!(plan.runs_for(OpaqueBucket::GBuffer).len(), 5);
    assert_eq!(plan.runs_for(OpaqueBucket::ForwardPbr).len(), 1);
    assert!(!plan.is_empty());

    plan.clear();
    assert!(plan.is_empty());
    assert!(plan.batches().is_empty());
    assert_eq!(plan.item_count(), 0);
    assert_eq!(plan.total_compacted_slots(), 0);
    assert!(!plan.has_bucket(OpaqueBucket::GBuffer));
}

#[test]
fn compaction_helpers_and_graph_feature_follow_batch_plan() {
    use acacia_render::feature::RenderFeature;
    use acacia_render::graph::RenderGraph;

    let empty = OpaqueBatches::empty();
    assert_eq!(compact_buffer_sizes(&empty), (20, 176));
    assert_eq!(
        compact_params(&empty),
        CompactParamsGpu {
            frustum_planes: [[0.0; 4]; MAX_COMPACT_CULL_PLANES],
            culling_mask: 0,
            cull_mode: 0,
            item_count: 0,
            visibility_word_count: 0,
            items_word_offset: 0,
            view_count: 0,
            _pad1: 0,
            _pad2: 0,
        }
    );
    assert_eq!(compact_workgroup_count(0), 0);
    assert_eq!(compact_workgroup_count(1), 1);
    assert_eq!(compact_workgroup_count(64), 1);
    assert_eq!(compact_workgroup_count(65), 2);

    let pbr = BatchPipelineSpec::Pbr {
        crossfade: false,
        double_sided: false,
    };
    let plan = build_opaque_batch_plan(
        vec![entry(OpaqueBucket::GBuffer, pbr, 1, MeshRef(1, 2, 0, 0, 0), 3, 7)],
        vec![0xFFFF_FFFF, 0],
        true,
        256,
    );
    assert_eq!(compact_buffer_sizes(&plan), (20, 176));
    assert_eq!(
        compact_params(&plan),
        CompactParamsGpu {
            frustum_planes: [[0.0; 4]; MAX_COMPACT_CULL_PLANES],
            culling_mask: 0,
            cull_mode: 0,
            item_count: 1,
            visibility_word_count: 2,
            items_word_offset: 3,
            view_count: 0,
            _pad1: 0,
            _pad2: 0,
        }
    );

    let feature = OpaqueCompactionFeature::new();
    assert_eq!(feature.produces().len(), 2);
    let mut empty_graph = RenderGraph::new(32, 32);
    feature.build(&mut empty_graph, &World::new());
    assert!(!empty_graph.has_resource("opaque_indirect_args"));

    let mut world = World::new();
    world.insert_resource(plan);
    let mut active_graph = RenderGraph::new(32, 32);
    feature.build(&mut active_graph, &world);
    assert!(active_graph.has_resource("opaque_indirect_args"));
    assert!(active_graph.has_resource("opaque_compacted_instances"));
}

#[test]
fn slice_binding_range_and_drive_opaque_buckets_deduplicate_and_fallback() {
    let sample_batch = OpaqueBatch {
        bucket: OpaqueBucket::Lit,
        pipeline: BatchPipelineSpec::Lit {
            alpha: AlphaVariant::Opaque,
            crossfade: false,
        },
        deformed: false,
        material_bind_group: dummy_bg(1),
        vertex_buffer: dummy_buf(1),
        index_buffer: dummy_buf(2),
        first_index: 0,
        base_vertex: 0,
        index_count: 3,
        compact_offset: 16,
        max_instances: 0,
    };
    assert_eq!(slice_binding_range(&sample_batch), (16 * 176, 176));

    #[derive(Default)]
    struct MockTarget {
        whole_model_ok: bool,
        fail_mat: bool,
        fail_vb: bool,
        fail_ib: bool,
        fail_slice: bool,
        multi_pipe: bool,
        empty_pipe: bool,
        pipe_not_ready: bool,
        events: Vec<String>,
    }

    impl OpaqueDrawTarget for MockTarget {
        type Pipeline = u32;

        fn bind_whole_model(&mut self) -> bool {
            self.events.push("bind_whole".into());
            self.whole_model_ok
        }

        fn resolve_pipelines(&mut self, spec: &BatchPipelineSpec) -> Result<Vec<Self::Pipeline>, acacia_gpu::GpuError> {
            if self.pipe_not_ready {
                return Err(acacia_gpu::GpuError::PipelineNotReady);
            }
            if self.empty_pipe {
                return Ok(Vec::new());
            }
            let id = match spec {
                BatchPipelineSpec::Lit { crossfade: false, .. } => 1,
                BatchPipelineSpec::Lit { crossfade: true, .. } => 2,
                _ => 3,
            };
            if self.multi_pipe {
                Ok(vec![id, id + 10])
            } else {
                Ok(vec![id])
            }
        }

        fn set_material(&mut self, bg: GpuBindGroupId) -> bool {
            self.events.push(format!("mat:{}", bg.to_bits()));
            !self.fail_mat
        }

        fn set_vertex_buffer(&mut self, vb: GpuBufferId) -> bool {
            self.events.push(format!("vb:{}", vb.to_bits()));
            !self.fail_vb
        }

        fn set_index_buffer(&mut self, ib: GpuBufferId) -> bool {
            self.events.push(format!("ib:{}", ib.to_bits()));
            !self.fail_ib
        }

        fn set_pipeline(&mut self, pipeline: &Self::Pipeline) {
            self.events.push(format!("pipe:{pipeline}"));
        }

        fn draw_run_indirect(&mut self, run: &DrawRun) {
            self.events.push(format!("run:{}:{}", run.first_batch, run.batch_count));
        }

        fn draw_batch_slice(&mut self, batch_idx: u32, _batch: &OpaqueBatch) -> bool {
            self.events.push(format!("slice:{batch_idx}"));
            !self.fail_slice
        }
    }

    let lit = BatchPipelineSpec::Lit {
        alpha: AlphaVariant::Opaque,
        crossfade: false,
    };
    let sources = vec![
        entry(OpaqueBucket::Lit, lit.clone(), 1, MeshRef(1, 2, 0, 0, 0), 0, 0),
        entry(OpaqueBucket::Lit, lit, 1, MeshRef(1, 2, 0, 36, 24), 1, 1),
    ];
    let whole_plan = build_opaque_batch_plan(sources.clone(), vec![0b11], true, 256);

    let mut whole_ok = MockTarget {
        whole_model_ok: true,
        ..Default::default()
    };
    assert!(drive_opaque_buckets(&mut whole_ok, &whole_plan, &[OpaqueBucket::Lit]));
    assert!(whole_ok.events.iter().any(|e| e == "run:0:2"));

    let mut whole_fail = MockTarget {
        whole_model_ok: false,
        ..Default::default()
    };
    assert!(!drive_opaque_buckets(
        &mut whole_fail,
        &whole_plan,
        &[OpaqueBucket::Lit]
    ));

    let slice_plan = build_opaque_batch_plan(sources, vec![0b11], false, 256);
    let mut slice_ok = MockTarget {
        multi_pipe: true,
        ..Default::default()
    };
    assert!(drive_opaque_buckets(&mut slice_ok, &slice_plan, &[OpaqueBucket::Lit]));
    assert_eq!(slice_ok.events.iter().filter(|e| e.starts_with("slice:")).count(), 4);

    for mut failing in [
        MockTarget {
            fail_mat: true,
            ..Default::default()
        },
        MockTarget {
            fail_vb: true,
            ..Default::default()
        },
        MockTarget {
            fail_ib: true,
            ..Default::default()
        },
        MockTarget {
            fail_slice: true,
            ..Default::default()
        },
        MockTarget {
            empty_pipe: true,
            ..Default::default()
        },
        MockTarget {
            pipe_not_ready: true,
            ..Default::default()
        },
    ] {
        assert!(!drive_opaque_buckets(&mut failing, &slice_plan, &[OpaqueBucket::Lit]));
    }
}

#[test]
fn secondary_camera_and_capture_views_clear_opaque_batches() {
    use crate::systems::camera_preparation::{finalize_camera_draws, is_main_opaque_view};

    assert!(is_main_opaque_view(true, false));
    assert!(!is_main_opaque_view(false, false));
    assert!(!is_main_opaque_view(true, true));
    assert!(!is_main_opaque_view(false, true));

    let pbr = BatchPipelineSpec::Pbr {
        crossfade: false,
        double_sided: false,
    };
    let plan = build_opaque_batch_plan(
        vec![entry(OpaqueBucket::GBuffer, pbr, 1, MeshRef(1, 2, 0, 0, 0), 0, 0)],
        vec![1],
        true,
        256,
    );
    assert!(!plan.is_empty());

    let mut world = World::new();
    world.insert_resource(plan);
    finalize_camera_draws(&mut world);
    assert!(
        !world.resource::<OpaqueBatches>().is_empty(),
        "main view without GPU leaves existing plan intact"
    );

    world.insert_resource(acacia_render3d::CaptureCamera3D {
        entity: acacia_core::Entity::new(1, 1),
        camera: acacia_render3d::Camera3D::default(),
        transform: acacia_ecs::GlobalTransform3D::identity(),
    });
    finalize_camera_draws(&mut world);
    assert!(
        world.resource::<OpaqueBatches>().is_empty(),
        "capture view without GPU clears stale opaque batches"
    );
}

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
        material_passes: passes,
        casts_shadows: false,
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
        entity_index: 2,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: mesh_a,
        vertex_buffer_override: None,
        model_matrix: Mat4::IDENTITY,
        bounds_center: Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_group: dummy_bg(2),
        slot: 4,
        pipelines: Arc::from([]),
        phase: MaterialPassPhase::Opaque,
        sort_key: SortKey::default(),
        crossfade: false,
    }];
    push_authored_bucket(&authored, &mut pool, &buffers, &mut out);
    assert_eq!(out.len(), 1);

    let pbr = BatchPipelineSpec::Pbr {
        crossfade: false,
        double_sided: false,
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
fn gpu_culled_batch_plan_packs_frustum_planes_layers_and_transparent_batches() {
    use crate::opaque_batches::CompactCullMode;
    use crate::opaque_batches::builder::{
        TransparentSourceEntry, build_gpu_culled_batch_plan, frustum_planes_from_frustum,
    };
    use crate::opaque_batches::compact::{compact_buffer_sizes, compact_params, ensure_gpu_cull_pass};

    let frustum = acacia_render3d::Camera3D::default().frustum(&acacia_ecs::GlobalTransform3D::identity());
    let planes = frustum_planes_from_frustum(&frustum);
    for (gpu_plane, cpu_plane) in planes.iter().zip(frustum.planes.iter()) {
        assert_eq!(
            *gpu_plane,
            [cpu_plane.normal.x, cpu_plane.normal.y, cpu_plane.normal.z, -cpu_plane.d]
        );
    }

    let unlit = BatchPipelineSpec::Unlit {
        alpha: AlphaVariant::Opaque,
        double_sided: false,
    };
    let transparent = vec![
        None,
        Some(TransparentSourceEntry {
            index_count: 18,
            table_slot: 7,
            instance_count: 1,
            gi_override: 0,
        }),
    ];
    let authored_transparent = vec![Some(TransparentSourceEntry {
        index_count: 24,
        table_slot: 9,
        instance_count: 1,
        gi_override: 0,
    })];
    let plan = build_gpu_culled_batch_plan(
        vec![entry(OpaqueBucket::Unlit, unlit, 1, MeshRef(1, 2, 0, 0, 0), 3, 10)],
        &transparent,
        &authored_transparent,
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
    assert_eq!(plan.indirect_templates().len(), 3);
    assert_eq!(plan.item_count(), 3);
    assert_eq!(plan.transparent_batch(0), None);
    let t_batch = plan.transparent_batch(1).expect("transparent batch");
    assert_eq!(t_batch.batch_index, 1);
    assert_eq!(t_batch.compact_offset, 16);
    assert_eq!(t_batch.max_instances, 16);
    let a_batch = plan.authored_transparent_batch(0).expect("authored transparent batch");
    assert_eq!(a_batch.batch_index, 2);
    assert_eq!(a_batch.compact_offset, 32);
    assert_eq!(a_batch.max_instances, 16);
    assert_eq!(plan.indirect_templates()[1].index_count, 18);
    assert_eq!(plan.indirect_templates()[2].index_count, 24);
    assert_eq!(plan.indirect_templates()[1].first_instance, 0);

    let params = compact_params(&plan);
    assert_eq!(params.cull_mode, 1);
    assert_eq!(params.view_count, 1);
    assert_eq!(params.culling_mask, 0b1010);
    assert_eq!(&params.frustum_planes[..6], &planes);
    assert_eq!(params.item_count, 3);
    assert_eq!(params.visibility_word_count, 0);
    assert_eq!(params.items_word_offset, 3);

    let (indirect_bytes, compacted_bytes) = compact_buffer_sizes(&plan);
    assert_eq!(
        indirect_bytes,
        3 * std::mem::size_of::<acacia_render3d::DrawIndexedIndirectArgs>() as u64
    );
    assert_eq!(
        compacted_bytes,
        48 * std::mem::size_of::<acacia_render3d::InstanceData>() as u64
    );

    // Transparent-only frustum-culled views must not be considered empty and must auto-insert compaction.
    let trans_only = build_gpu_culled_batch_plan(Vec::new(), &transparent, &[], planes, 1, true, 256);
    assert!(!trans_only.is_empty());
    assert!(trans_only.batches().is_empty());
    assert_eq!(trans_only.indirect_templates().len(), 1);
    let mut world = World::new();
    world.insert_resource(trans_only);
    let mut graph = acacia_render::graph::RenderGraph::new(64, 64);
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
    };
    let main_plan = build_opaque_batch_plan(
        vec![entry(OpaqueBucket::GBuffer, pbr, 1, MeshRef(1, 2, 0, 0, 0), 0, 5)],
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
            Vec::new(),
            &[Some(crate::opaque_batches::builder::TransparentSourceEntry {
                index_count: 6,
                table_slot: 0,
                instance_count: 1,
                gi_override: 0,
            })],
            &[],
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
