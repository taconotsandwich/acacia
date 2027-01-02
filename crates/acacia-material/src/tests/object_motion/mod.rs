use acacia_gpu::GpuTextureId;
use acacia_post::{AcaciaCompositeFeature, AcaciaTonemapFeature};
use acacia_render::EnvironmentEffects;
use acacia_render::camera::CameraClearMode;
use acacia_render::debug::compiled_pass_names;
use acacia_render::engine::{NativeRenderFeature, RhiRenderGraph};
use acacia_rhi::TextureFormat;

use super::*;
use crate::features::AcaciaOpaqueFeature;
use crate::pbr_features::{AcaciaDeferredLightingFeature, AcaciaForwardOpaquePbrFeature, AcaciaGBufferFeature};

fn world_with_motion(motion_vectors: bool) -> World {
    let mut world = World::new();
    world.insert_resource(CurrentRenderCameraOutput {
        clear_mode: CameraClearMode::Sky,
        clears_color: true,
        clears_depth: true,
        draws_sky: true,
        environment_effects: EnvironmentEffects::ALL,
        pre_exposure: 1.0,
        capture: false,
        motion_vectors,
        jitters: false,
    });
    world
}

/// The deferred opaque passes, the object motion, a pass that samples it,
/// and the passes to the swapchain, as compiled.
fn deferred_pass_names(world: &World) -> Vec<String> {
    let mut graph = RhiRenderGraph::new(64, 64);
    acacia_render::engine::run_feature_passes(&AcaciaGBufferFeature, &mut graph, world);
    acacia_render::engine::run_feature_passes(&AcaciaDeferredLightingFeature, &mut graph, world);
    acacia_render::engine::run_feature_passes(&AcaciaOpaqueFeature, &mut graph, world);
    acacia_render::engine::run_feature_passes(&AcaciaForwardOpaquePbrFeature, &mut graph, world);
    acacia_render::engine::run_feature_passes(&AcaciaObjectMotionFeature, &mut graph, world);
    if graph.has_resource(MOTION) {
        graph.add_pass("motion_probe", |b| {
            b.read(MOTION);
            b.write_color("hdr", TextureFormat::Rgba16Float);
        });
    }
    acacia_render::engine::run_feature_passes(&AcaciaTonemapFeature::new(), &mut graph, world);
    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    acacia_render::engine::run_feature_passes(&AcaciaCompositeFeature, &mut graph, world);
    graph.set_output("swapchain");
    let compiled = graph.compile().expect("graph should compile");
    compiled_pass_names(&graph, &compiled)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

#[test]
fn object_motion_draws_only_in_outputs_that_sample_motion() {
    for motion_vectors in [false, true] {
        let world = world_with_motion(motion_vectors);
        assert_eq!(AcaciaObjectMotionFeature.draws_in_output(&world), motion_vectors);
        let names = deferred_pass_names(&world);
        assert_eq!(
            names.iter().any(|name| name == "object_motion"),
            motion_vectors,
            "{names:?}"
        );
    }
    assert!(!AcaciaObjectMotionFeature.draws_in_output(&World::new()));
}

#[test]
fn object_motion_follows_every_pass_that_draws_the_depth() {
    let names = deferred_pass_names(&world_with_motion(true));
    let pos = |name: &str| {
        names
            .iter()
            .position(|candidate| candidate == name)
            .unwrap_or_else(|| panic!("{name} missing from {names:?}"))
    };
    let motion = pos("object_motion");
    for opaque in ["gbuffer", "deferred_lighting", "unlit_forward", "forward_opaque_pbr"] {
        assert!(pos(opaque) < motion, "{opaque} after object_motion: {names:?}");
    }
    assert!(motion < pos("motion_probe"), "{names:?}");
}

#[test]
fn object_motion_warmup_selects_needed_pipeline_variants() {
    use acacia_ecs::WorldTransform3D;
    use acacia_render3d::MeshRenderer;

    let mut world = World::new();
    world.register_component::<MeshRenderer>("MeshRenderer");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.insert_resource(crate::MaterialStore::new());

    fn add_mat(world: &mut World, material: crate::UnlitMaterial) {
        let entity = world.spawn();
        let renderer = MeshRenderer::default().with_material(acacia_core::AssetRef::new(acacia_core::AssetId::new()));
        world
            .resource_mut::<crate::MaterialStore>()
            .insert(renderer.material().into(), material);
        world.add_component(entity, renderer);
        world.add_component(entity, WorldTransform3D::identity());
    }

    assert_eq!(warmup::needed_variants(&world), warmup::NeededMotionVariants::default());

    // Blend materials never write motion.
    add_mat(
        &mut world,
        crate::UnlitMaterial {
            alpha_mode: acacia_core::AlphaMode::Blend,
            ..Default::default()
        },
    );
    assert_eq!(warmup::needed_variants(&world), warmup::NeededMotionVariants::default());

    // Double-sided rigid opaque selects only rigid double-sided pipeline.
    add_mat(
        &mut world,
        crate::UnlitMaterial {
            double_sided: true,
            ..Default::default()
        },
    );
    assert_eq!(
        warmup::needed_variants(&world),
        warmup::NeededMotionVariants {
            deformed: [false, false],
            rigid: [false, true],
        }
    );

    // Single-sided rigid opaque selects both rigid sides; deformed stays off without skinned meshes.
    add_mat(&mut world, crate::UnlitMaterial::default());
    assert_eq!(
        warmup::needed_variants(&world),
        warmup::NeededMotionVariants {
            deformed: [false, false],
            rigid: [true, true],
        }
    );

    // A skinned mesh with a double-sided material enables deformed[1].
    world.register_component::<acacia_render3d::SkinnedMeshRenderer>("SkinnedMeshRenderer");
    let skinned = world.spawn();
    let skinned_renderer = MeshRenderer::default();
    world.resource_mut::<crate::MaterialStore>().insert(
        skinned_renderer.material().into(),
        crate::UnlitMaterial {
            double_sided: true,
            ..Default::default()
        },
    );
    world.add_component(skinned, skinned_renderer);
    world.add_component(skinned, acacia_render3d::SkinnedMeshRenderer::default());
    assert_eq!(
        warmup::needed_variants(&world),
        warmup::NeededMotionVariants {
            deformed: [false, true],
            rigid: [true, true],
        }
    );

    // Lit materials select single-sided rigid pipeline.
    let mut lit_world = World::new();
    let mut lit_store = crate::MaterialStore::new();
    lit_store.insert(
        acacia_render3d::MaterialId(acacia_core::AssetId::new()),
        crate::LitMaterial::default(),
    );
    lit_world.insert_resource(lit_store);
    let lit_needed = warmup::needed_variants(&lit_world);
    assert_eq!(
        lit_needed,
        warmup::NeededMotionVariants {
            deformed: [false, false],
            rigid: [true, false],
        }
    );
    assert_eq!(
        lit_needed.entries(),
        [
            (MotionDrawMode::Deformed, false, false),
            (MotionDrawMode::Deformed, true, false),
            (MotionDrawMode::Rigid, false, true),
            (MotionDrawMode::Rigid, true, false),
        ]
    );
}

#[test]
fn object_motion_pass_reads_opaque_compaction_when_present() {
    use crate::opaque_batches::builder::{OpaqueSourceEntry, build_opaque_batch_plan};
    use crate::opaque_batches::{AcaciaOpaqueCompactionFeature, AlphaVariant, BatchPipelineSpec, OpaqueBucket};
    use acacia_gpu::{GpuBindGroupId, GpuBufferId};

    let mut world = world_with_motion(true);
    let plan = build_opaque_batch_plan(
        vec![OpaqueSourceEntry {
            bucket: OpaqueBucket::Unlit,
            pipeline: BatchPipelineSpec::Unlit {
                alpha: AlphaVariant::Opaque,
                double_sided: false,
                shader: crate::draw::DrawShader::Builtin,
            },
            deformed: false,
            material_bind_group: GpuBindGroupId::PLACEHOLDER,
            mesh_kind: 0,
            vertex_buffer: GpuBufferId::PLACEHOLDER,
            index_buffer: GpuBufferId::PLACEHOLDER,
            first_index: 0,
            base_vertex: 0,
            index_count: 6,
            table_slot: 0,
            instance_count: 1,
            visibility_index: 0,
            gi_override: 0,
        }],
        vec![1],
        true,
        256,
    );
    world.insert_resource(plan);

    let mut graph = RhiRenderGraph::new(64, 64);
    acacia_render::engine::run_feature_passes(&AcaciaOpaqueCompactionFeature::new(), &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaGBufferFeature, &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaObjectMotionFeature, &mut graph, &world);
    graph.add_pass("motion_probe", |b| {
        b.read(MOTION);
        b.write_color("swapchain", TextureFormat::Rgba8Unorm);
    });
    graph.set_output("swapchain");
    let compiled = graph.compile().expect("graph with compaction compiles");
    let names: Vec<String> = compiled_pass_names(&graph, &compiled)
        .into_iter()
        .map(str::to_owned)
        .collect();
    let compact_pos = names
        .iter()
        .position(|n| n == "opaque_compact")
        .expect("opaque_compact");
    let motion_pos = names.iter().position(|n| n == "object_motion").expect("object_motion");
    assert!(compact_pos < motion_pos, "compaction precedes object motion: {names:?}");
}

#[test]
fn drive_rigid_motion_buckets_skips_deformed_and_deduplicates_state() {
    use crate::opaque_batches::builder::{OpaqueSourceEntry, build_opaque_batch_plan};
    use crate::opaque_batches::draw::{RigidMotionTarget, drive_rigid_motion_buckets};
    use crate::opaque_batches::{AlphaVariant, BatchPipelineSpec, DrawRun, OpaqueBatch, OpaqueBucket};
    use acacia_gpu::{GpuBindGroupId, GpuBufferId};

    let bg = |id: u32| GpuBindGroupId::from_parts(id, 1).unwrap();
    let buf = |id: u32| GpuBufferId::from_parts(id, 1).unwrap();
    let entry = |bucket, pipeline, deformed, mat, vb, ib, slot| OpaqueSourceEntry {
        bucket,
        pipeline,
        deformed,
        material_bind_group: bg(mat),
        mesh_kind: 0,
        vertex_buffer: buf(vb),
        index_buffer: buf(ib),
        first_index: 0,
        base_vertex: 0,
        index_count: 6,
        table_slot: slot,
        instance_count: 1,
        visibility_index: slot,
        gi_override: 0,
    };

    let sources = vec![
        // Rigid GBuffer + Rigid Unlit sharing pooled buffers and single-sided state.
        entry(
            OpaqueBucket::GBuffer,
            BatchPipelineSpec::Pbr {
                crossfade: false,
                double_sided: false,
                shader: crate::draw::DrawShader::Builtin,
            },
            false,
            1,
            10,
            20,
            0,
        ),
        entry(
            OpaqueBucket::Unlit,
            BatchPipelineSpec::Unlit {
                alpha: AlphaVariant::Opaque,
                double_sided: false,
                shader: crate::draw::DrawShader::Builtin,
            },
            false,
            2,
            10,
            20,
            1,
        ),
        // Double-sided unlit switches pipeline only.
        entry(
            OpaqueBucket::Unlit,
            BatchPipelineSpec::Unlit {
                alpha: AlphaVariant::Opaque,
                double_sided: true,
                shader: crate::draw::DrawShader::Builtin,
            },
            false,
            3,
            10,
            20,
            2,
        ),
        // Deformed batches must be skipped by rigid motion.
        entry(
            OpaqueBucket::GBuffer,
            BatchPipelineSpec::Pbr {
                crossfade: false,
                double_sided: false,
                shader: crate::draw::DrawShader::Builtin,
            },
            true,
            5,
            11,
            20,
            4,
        ),
        // Transmissive bucket is excluded from MOTION_BUCKETS.
        entry(
            OpaqueBucket::ForwardTransmissive,
            BatchPipelineSpec::Pbr {
                crossfade: false,
                double_sided: false,
                shader: crate::draw::DrawShader::Builtin,
            },
            false,
            6,
            10,
            20,
            5,
        ),
    ];

    #[derive(Default)]
    struct MockMotion {
        events: Vec<String>,
    }
    impl RigidMotionTarget for MockMotion {
        fn bind_whole_instances(&mut self) -> bool {
            self.events.push("whole".into());
            true
        }
        fn set_pipeline(&mut self, double_sided: bool) -> bool {
            self.events.push(format!("pipe:{double_sided}"));
            true
        }
        fn set_vertex_buffer(&mut self, vb: GpuBufferId) -> bool {
            self.events.push(format!("vb:{}", vb.value()));
            true
        }
        fn set_index_buffer(&mut self, ib: GpuBufferId) -> bool {
            self.events.push(format!("ib:{}", ib.value()));
            true
        }
        fn draw_run_indirect(&mut self, run: &DrawRun) {
            self.events.push(format!("run:{}:{}", run.first_batch, run.batch_count));
        }
        fn draw_batch_slice(&mut self, batch_idx: u32, batch: &OpaqueBatch) -> bool {
            self.events.push(format!("slice:{batch_idx}:{}", batch.compact_offset));
            true
        }
    }

    let whole_plan = build_opaque_batch_plan(sources.clone(), vec![0xFF], true, 256);
    let mut whole_mock = MockMotion::default();
    assert!(drive_rigid_motion_buckets(&mut whole_mock, &whole_plan, MOTION_BUCKETS));
    assert_eq!(whole_mock.events.iter().filter(|e| *e == "whole").count(), 1);
    assert_eq!(whole_mock.events.iter().filter(|e| e.starts_with("vb:")).count(), 1);
    assert_eq!(whole_mock.events.iter().filter(|e| e.starts_with("ib:")).count(), 1);
    assert_eq!(
        whole_mock.events.iter().filter(|e| e.starts_with("pipe:")).count(),
        2,
        "single-sided shared across GBuffer and Unlit, then double-sided"
    );
    assert_eq!(
        whole_mock.events.iter().filter(|e| e.starts_with("run:")).count(),
        3,
        "only the 3 rigid runs in MOTION_BUCKETS draw"
    );

    let slice_plan = build_opaque_batch_plan(sources, vec![0xFF], false, 256);
    let mut slice_mock = MockMotion::default();
    assert!(drive_rigid_motion_buckets(&mut slice_mock, &slice_plan, MOTION_BUCKETS));
    assert_eq!(slice_mock.events.iter().filter(|e| *e == "whole").count(), 0);
    assert_eq!(slice_mock.events.iter().filter(|e| e.starts_with("slice:")).count(), 3);
}
