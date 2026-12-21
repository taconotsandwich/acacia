use super::*;
use acacia_ecs::World;
use acacia_gpu::GpuTextureId;
use acacia_render::engine::{NativeRenderFeature, RhiRenderGraph};
use acacia_render::pass::PassKind;

fn default_feature() -> AcaciaGpuCullFeature {
    AcaciaGpuCullFeature::default()
}

// --- Metadata tests ---

#[test]
fn feature_id() {
    assert_eq!(default_feature().id(), "acacia::gpu_cull");
}

#[test]
fn feature_name() {
    assert_eq!(default_feature().name(), "GPU Culling");
}

#[test]
fn feature_description() {
    assert_eq!(
        default_feature().description(),
        "Frustum and occlusion culling on the GPU"
    );
}

#[test]
fn feature_is_active_by_default() {
    assert!(default_feature().is_active());
}

#[test]
fn requires_no_external_buffers() {
    let reqs = default_feature().requires();
    assert!(reqs.is_empty());
}

#[test]
fn produces_instance_data_indirect_args_and_visible_instances() {
    let prods = default_feature().produces();
    assert_eq!(prods.len(), 3);
    assert_eq!(prods[0], PipelineSlot::Buffer("instance_data".into()));
    assert_eq!(prods[1], PipelineSlot::Buffer("indirect_args".into()));
    assert_eq!(prods[2], PipelineSlot::Buffer("visible_instances".into()));
}

// --- Buffer size tests ---

#[test]
fn indirect_args_size_is_20_bytes() {
    let feature = default_feature();
    assert_eq!(feature.indirect_args_size(), 20);
}

#[test]
fn visible_instances_size_matches_max() {
    let feature = AcaciaGpuCullFeature {
        max_instances: 1024,
        ..Default::default()
    };
    assert_eq!(feature.visible_instances_size(), 1024 * 4);
}

#[test]
fn instance_data_size_matches_max() {
    let feature = AcaciaGpuCullFeature {
        max_instances: 1024,
        ..Default::default()
    };
    assert_eq!(feature.instance_data_size(), 1024 * 176);
}

#[test]
fn multi_batch_indirect_args_hold_one_record_per_batch_and_at_least_one() {
    let feature = AcaciaGpuCullFeature {
        multi_batch: Some(MultiBatchCull {
            batch_count: 3,
            max_per_batch: 64,
        }),
        ..Default::default()
    };
    assert_eq!(feature.indirect_args_size(), 3 * 20);

    let empty = AcaciaGpuCullFeature {
        multi_batch: Some(MultiBatchCull {
            batch_count: 0,
            max_per_batch: 64,
        }),
        ..Default::default()
    };
    assert_eq!(empty.indirect_args_size(), 20);
}

#[test]
fn zero_max_instances_sizes() {
    let feature = AcaciaGpuCullFeature {
        max_instances: 0,
        ..Default::default()
    };
    assert_eq!(feature.indirect_args_size(), 20);
    assert_eq!(feature.visible_instances_size(), 0);
    assert_eq!(feature.instance_data_size(), 0);
}

// --- Graph construction tests ---

fn build_graph(feature: &AcaciaGpuCullFeature) -> RhiRenderGraph {
    let world = World::new();
    let mut graph = RhiRenderGraph::new(1920, 1080);
    acacia_render::engine::run_feature_passes(feature, &mut graph, &world);
    graph
}

#[test]
fn build_creates_two_compute_passes() {
    let graph = build_graph(&default_feature());
    assert_eq!(graph.pass_count(), 2);
    assert_eq!(graph.pass(0).unwrap().kind(), PassKind::Compute);
    assert_eq!(graph.pass(1).unwrap().kind(), PassKind::Compute);
}

#[test]
fn build_pass_names() {
    let graph = build_graph(&default_feature());
    assert_eq!(graph.pass(0).unwrap().name(), "upload_instances");
    assert_eq!(graph.pass(1).unwrap().name(), "gpu_cull");
}

#[test]
fn build_creates_expected_resources() {
    let graph = build_graph(&default_feature());
    // instance_data, indirect_args, visible_instances
    assert_eq!(graph.resource_count(), 3);
    assert!(graph.has_resource("instance_data"));
    assert!(graph.has_resource("indirect_args"));
    assert!(graph.has_resource("visible_instances"));
}

#[test]
fn gpu_cull_reads_instance_data() {
    let graph = build_graph(&default_feature());
    let gpu_cull_pass = graph.pass(1).unwrap();
    assert_eq!(gpu_cull_pass.buffer_reads().len(), 1);
    let instance_data_id = graph.resource_id("instance_data").unwrap();
    assert_eq!(gpu_cull_pass.buffer_reads()[0], instance_data_id);
}

#[test]
fn gpu_cull_writes_two_buffers() {
    let graph = build_graph(&default_feature());
    let gpu_cull_pass = graph.pass(1).unwrap();
    assert_eq!(gpu_cull_pass.buffer_writes().len(), 2);
}

#[test]
fn upload_comes_before_cull_in_compiled_graph() {
    let feature = default_feature();
    let world = World::new();
    let mut graph = RhiRenderGraph::new(1920, 1080);
    acacia_render::engine::run_feature_passes(&feature, &mut graph, &world);

    // Add a consumer so the passes are not dead-eliminated, plus an output.
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("consumer", |b| {
        b.read_buffer("indirect_args");
        b.read_buffer("visible_instances");
        b.write_to("swap");
    });
    graph.set_output("swap");

    let compiled = graph.compile().unwrap();
    let names: Vec<&str> = compiled
        .pass_order
        .iter()
        .map(|id| graph.pass(id.value()).unwrap().name())
        .collect();

    let upload_idx = names.iter().position(|&n| n == "upload_instances").unwrap();
    let cull_idx = names.iter().position(|&n| n == "gpu_cull").unwrap();
    assert!(
        upload_idx < cull_idx,
        "upload_instances (idx {upload_idx}) must precede gpu_cull (idx {cull_idx})"
    );
}

#[test]
fn zero_max_instances_builds_without_error() {
    let feature = AcaciaGpuCullFeature {
        max_instances: 0,
        ..Default::default()
    };
    let graph = build_graph(&feature);
    assert_eq!(graph.pass_count(), 2);
    assert_eq!(graph.resource_count(), 3);
}

// --- HiZ field tests ---

#[test]
fn default_has_hiz_enabled() {
    let feature = default_feature();
    assert!(feature.hiz_enabled);
}

#[test]
fn hiz_disabled_builds_without_hiz_pyramid() {
    let feature = AcaciaGpuCullFeature {
        hiz_enabled: false,
        ..Default::default()
    };
    let graph = build_graph(&feature);
    // Should still produce the same 3 resources (no hiz_pyramid read).
    assert_eq!(graph.resource_count(), 3);
    assert!(!graph.has_resource("hiz_pyramid"));
}

#[test]
fn hiz_enabled_without_pyramid_resource_builds_ok() {
    // hiz_enabled is true, but no AcaciaHiZBuildFeature was registered so
    // hiz_pyramid does not exist in the graph. The feature should
    // gracefully skip the HiZ dependency.
    let feature = AcaciaGpuCullFeature {
        hiz_enabled: true,
        ..Default::default()
    };
    let graph = build_graph(&feature);
    assert_eq!(graph.resource_count(), 3);
    assert!(!graph.has_resource("hiz_pyramid"));
}

#[test]
fn compile_rejects_unconsumed_cull_outputs() {
    let feature = default_feature();
    let world = World::new();
    let mut graph = RhiRenderGraph::new(1920, 1080);
    acacia_render::engine::run_feature_passes(&feature, &mut graph, &world);

    // Set up an output that does NOT consume indirect_args or visible_instances.
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("unrelated", |b| {
        b.write_to("swap");
    });
    graph.set_output("swap");

    assert!(matches!(
        graph.compile(),
        Err(acacia_render::error::RenderGraphError::OrphanWriter { pass, resource })
            if pass == "gpu_cull" && resource == "indirect_args"
    ));
}

// --- Two-phase occlusion (#14) ---

#[test]
fn default_two_phase_is_none() {
    assert!(default_feature().two_phase.is_none());
}

#[test]
fn single_phase_produces_three_resources() {
    // The opt-in two-phase output must not leak into the default feature.
    let prods = default_feature().produces();
    assert_eq!(prods.len(), 3);
    assert!(
        !prods
            .iter()
            .any(|p| matches!(p, PipelineSlot::Buffer(n) if n == "rejected_instances"))
    );
}

#[test]
fn two_phase_produces_rejected_buffer() {
    let feature = AcaciaGpuCullFeature {
        two_phase: Some(TwoPhaseCull { max_rejected: 0 }),
        ..Default::default()
    };
    let prods = feature.produces();
    assert_eq!(prods.len(), 4);
    assert_eq!(
        prods[3],
        PipelineSlot::Buffer("rejected_instances".into()),
        "two-phase adds the rejected list as a fourth output"
    );
}

#[test]
fn rejected_indices_size_none_when_disabled() {
    assert_eq!(default_feature().rejected_indices_size(), None);
}

#[test]
fn rejected_indices_size_defaults_to_max_instances_plus_count() {
    // max_rejected = 0 means "size for the worst case (every instance)".
    let feature = AcaciaGpuCullFeature {
        max_instances: 1024,
        two_phase: Some(TwoPhaseCull { max_rejected: 0 }),
        ..Default::default()
    };
    // (1024 indices + 1 count word) * 4 bytes.
    assert_eq!(feature.rejected_indices_size(), Some((1024 + 1) * 4));
}

#[test]
fn rejected_indices_size_uses_explicit_capacity() {
    let feature = AcaciaGpuCullFeature {
        max_instances: 1024,
        two_phase: Some(TwoPhaseCull { max_rejected: 16 }),
        ..Default::default()
    };
    assert_eq!(feature.rejected_indices_size(), Some((16 + 1) * 4));
}

#[test]
fn two_phase_build_declares_rejected_resource() {
    let feature = AcaciaGpuCullFeature {
        two_phase: Some(TwoPhaseCull { max_rejected: 0 }),
        ..Default::default()
    };
    let graph = build_graph(&feature);
    // instance_data, indirect_args, visible_instances, rejected_instances.
    assert_eq!(graph.resource_count(), 4);
    assert!(graph.has_resource("rejected_instances"));
}

#[test]
fn single_phase_build_has_no_rejected_resource() {
    let graph = build_graph(&default_feature());
    assert_eq!(graph.resource_count(), 3);
    assert!(!graph.has_resource("rejected_instances"));
}

// --- Shader resolver: gating keeps single-phase byte-identical ---

/// Every single-phase variant must compile `cs_main` and must NOT leak any
/// two-phase guard, binding, or entry point. This is the byte-identity
/// guarantee for the existing #3-#5 path expressed structurally: the
/// `TWO_PHASE` / `PHASE2` blocks are fully dropped when their guard is off.
#[test]
fn single_phase_shader_excludes_two_phase_constructs() {
    for has_hiz in [false, true] {
        for multi_batch in [false, true] {
            let src = cull_shader_source_with(has_hiz, multi_batch);
            assert!(src.contains("fn cs_main"), "single-phase keeps cs_main");
            assert!(
                !src.contains("fn cs_phase1") && !src.contains("fn cs_phase2"),
                "single-phase must not emit phase entry points (hiz={has_hiz}, mb={multi_batch})"
            );
            assert!(
                !src.contains("rejected_indices"),
                "single-phase must not emit the rejected binding"
            );
            // The single-phase visible binding is a plain u32 array, never
            // the atomic-array form the two-phase path uses.
            assert!(
                src.contains("visible_indices: array<u32>"),
                "single-phase keeps the plain u32 visible binding"
            );
        }
    }
}

/// The `Single` resolver path is independent of the (forced-on) HiZ in the
/// two-phase builders: building `Single` must be exactly the legacy
/// two-argument output, with no phase guards consulted.
#[test]
fn single_phase_guards_match_legacy_two_arg() {
    for has_hiz in [false, true] {
        for multi_batch in [false, true] {
            assert_eq!(
                cull_shader_source_guards(has_hiz, multi_batch, CullPhase::Single),
                cull_shader_source_with(has_hiz, multi_batch),
                "CullPhase::Single must equal the legacy resolver output"
            );
        }
    }
}

#[test]
fn phase1_shader_has_phase1_entry_and_bindings() {
    let src = two_phase_cull_phase1_source();
    assert!(src.contains("fn cs_phase1"), "phase 1 emits cs_phase1");
    assert!(!src.contains("fn cs_main"), "phase 1 drops cs_main");
    assert!(!src.contains("fn cs_phase2"), "phase 1 drops cs_phase2");
    // Phase-1 bindings: visible(2), rejected(3) as atomic arrays, hiz(4).
    assert!(src.contains("@group(0) @binding(2) var<storage, read_write> visible_indices: array<atomic<u32>>"));
    assert!(src.contains("@group(0) @binding(3) var<storage, read_write> rejected_indices: array<atomic<u32>>"));
    assert!(src.contains("@group(0) @binding(4) var<storage, read> hiz_pyramid"));
    // HiZ helpers must be inlined for the occlusion test.
    assert!(src.contains("fn hiz_cull"), "phase 1 needs the HiZ helpers");
    // The single-phase `indirect_args` storage binding must not be emitted
    // (the unused `struct DrawIndexedIndirectArgs` may remain; only the
    // binding counts against the storage-buffer budget).
    assert!(
        !src.contains("var<storage, read_write> indirect_args"),
        "phase 1 must not bind indirect_args"
    );
}

#[test]
fn phase2_shader_has_phase2_entry_and_bindings() {
    let src = two_phase_cull_phase2_source();
    assert!(src.contains("fn cs_phase2"), "phase 2 emits cs_phase2");
    assert!(!src.contains("fn cs_main"), "phase 2 drops cs_main");
    assert!(!src.contains("fn cs_phase1"), "phase 2 drops cs_phase1");
    // Phase-2 bindings: rejected(2) read-only input, visible(3) rw, hiz(4).
    assert!(src.contains("@group(0) @binding(2) var<storage, read> rejected_indices: array<u32>"));
    assert!(src.contains("@group(0) @binding(3) var<storage, read_write> visible_indices: array<atomic<u32>>"));
    assert!(src.contains("@group(0) @binding(4) var<storage, read> hiz_pyramid"));
    assert!(src.contains("fn hiz_cull"), "phase 2 needs the HiZ helpers");
    assert!(
        !src.contains("var<storage, read_write> indirect_args"),
        "phase 2 must not bind indirect_args"
    );
}

/// All six resolver variants (single-phase x {hiz, multi_batch} plus the two
/// phases) must pass the build-time WGSL validator, proving the define gating
/// never emits a malformed AOT input module.
#[test]
fn all_cull_variants_are_valid_wgsl() {
    let mut variants: Vec<(&str, String)> = Vec::new();
    for has_hiz in [false, true] {
        for multi_batch in [false, true] {
            let label = match (has_hiz, multi_batch) {
                (false, false) => "single",
                (true, false) => "single+hiz",
                (false, true) => "single+mb",
                (true, true) => "single+hiz+mb",
            };
            variants.push((label, cull_shader_source_with(has_hiz, multi_batch)));
        }
    }
    variants.push(("phase1", two_phase_cull_phase1_source()));
    variants.push(("phase2", two_phase_cull_phase2_source()));

    for (label, src) in &variants {
        acacia_shader::validate_composed_wgsl(src)
            .unwrap_or_else(|e| panic!("{label} variant failed to validate:\n{e}\n{src}"));
    }
}

#[test]
fn multi_batch_reset_args_clears_counts_and_gates_first_instance() {
    let template = [
        DrawIndexedIndirectArgs {
            index_count: 12,
            instance_count: 7,
            first_index: 0,
            base_vertex: 0,
            first_instance: 99,
        },
        DrawIndexedIndirectArgs {
            index_count: 24,
            instance_count: 3,
            first_index: 12,
            base_vertex: 4,
            first_instance: 88,
        },
        DrawIndexedIndirectArgs {
            index_count: 36,
            instance_count: 5,
            first_index: 36,
            base_vertex: 12,
            first_instance: 77,
        },
    ];
    let segmented = multi_batch_reset_args(&template, 3, 64, true);
    assert_eq!(segmented.len(), 3);
    assert_eq!(
        segmented.iter().map(|a| a.instance_count).collect::<Vec<_>>(),
        [0, 0, 0]
    );
    assert_eq!(
        segmented.iter().map(|a| a.first_instance).collect::<Vec<_>>(),
        [0, 64, 128]
    );
    assert_eq!(segmented[2].index_count, 36);
    assert_eq!(segmented[2].first_index, 36);
    assert_eq!(segmented[2].base_vertex, 12);

    let flat = multi_batch_reset_args(&template, 3, 64, false);
    assert_eq!(flat.iter().map(|a| a.first_instance).collect::<Vec<_>>(), [0, 0, 0]);
}

#[test]
fn gpu_cull_indirect_args_buffer_has_indirect_and_storage_usages() {
    use std::sync::{Arc, Mutex};

    use acacia_gpu::{BindGroupStore, BufferPool, BufferStore, PipelineCache, SamplerCache, TexturePool, TextureStore};
    use acacia_rhi::BufferUsages;

    let Some(gpu) = acacia_gpu_test_support::linked_gpu() else {
        return;
    };
    let world = acacia_ecs::World::new();
    let mut graph = RhiRenderGraph::new(64, 64);
    acacia_render::engine::run_feature_passes(&default_feature(), &mut graph, &world);

    let observed_usage = Arc::new(Mutex::new(None));
    let observed_usage_pass = Arc::clone(&observed_usage);
    graph.add_compute_pass("inspect_indirect_args", |b| {
        let indirect_id = b.read_buffer("indirect_args");
        b.keep();
        b.set_compute_execute(move |_ctx, res| {
            let handle = res
                .allocations
                .buffer_handle(indirect_id)
                .expect("indirect_args allocated");
            let buf = res.buffers.get(handle).expect("indirect_args buffer in store");
            *observed_usage_pass.lock().unwrap() = Some(buf.usage());
        });
    });
    graph.add_pass("present", |b| {
        b.write_color("out", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.set_output("out");

    let mut texture_pool = TexturePool::new();
    let mut buffer_pool = BufferPool::new();
    let mut textures = TextureStore::new();
    let mut buffers = BufferStore::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    graph
        .execute(
            &gpu,
            &mut texture_pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
        )
        .unwrap();

    let usage = observed_usage
        .lock()
        .unwrap()
        .expect("inspect_indirect_args pass executed");
    assert!(
        usage
            .contains(BufferUsages::INDIRECT | BufferUsages::STORAGE | BufferUsages::COPY_SRC | BufferUsages::COPY_DST)
    );
}
