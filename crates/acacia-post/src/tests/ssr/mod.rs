use acacia_core::engine::EntityBits;
use acacia_gpu::{GpuTextureId, TexturePool};
use acacia_render::debug::{compiled_pass_names, compiled_to_dot, pass_names};
use acacia_render::engine::{NativeRenderFeature, RhiRenderGraph};
use acacia_render::feature::PipelineSlot;
use acacia_render::pass::PassKind;
use acacia_render::{
    AcaciaRenderer, CameraSourceKind, CompiledGraph, CurrentRenderView, CurrentViewHistory, FrameTargetKind,
    RenderViewSpace, ViewHistoryStore, ViewKey, ViewShape, ViewTarget,
};
use encase::ShaderSize;
use glam::Quat;

use crate::ssr_temporal::{
    HISTORY_ENCODED, HIZ_ENCODED, RESOLVE_ENCODED, SsrProducer, SsrSourceFrame, TRACE_ENCODED, prepare_ssr_output,
};
use crate::uniforms::SsrParamsGpu;

use super::history::AcaciaSsrSceneHistoryFeature;
use super::*;

#[test]
fn ssr_requires_correct_inputs() {
    let feature = AcaciaSsrFeature::new();
    let requires = feature.requires();
    assert_eq!(requires.len(), 3);
    assert!(requires.contains(&PipelineSlot::Color("depth_linear".into())));
    assert!(requires.contains(&PipelineSlot::Color("normal".into())));
    assert!(requires.contains(&PipelineSlot::Color("metallic_roughness".into())));
}

#[test]
fn ssr_produces_ssr_result() {
    let feature = AcaciaSsrFeature::new();
    let produces = feature.produces();
    assert_eq!(produces.len(), 1);
    assert!(produces.contains(&PipelineSlot::Color("ssr_result".into())));
}

#[test]
fn ssr_id_and_name() {
    let feature = AcaciaSsrFeature::new();
    assert_eq!(feature.id(), "acacia::ssr");
    assert_eq!(feature.name(), "Screen-Space Reflections");
    assert!(!feature.description().is_empty());
}

#[test]
fn scene_captures_render_without_ssr() {
    assert!(!AcaciaSsrFeature::new().in_capture());
}

#[test]
fn ssr_params_gpu_layout_matches_shader() {
    // Six matrices plus the trace/history scalars, 16-byte aligned.
    assert_eq!(SsrParamsGpu::SHADER_SIZE.get(), 416);
    assert_eq!(SsrParamsGpu::SHADER_SIZE.get() % 16, 0);
}

/// Requirement: for a flat mirror with normal (0,0,-1) in view space,
/// the reflected ray of view direction (0,0,-1) equals (0,0,1).
#[test]
fn ssr_ray_direction_flat_mirror() {
    let view_dir = glam::Vec3::new(0.0, 0.0, -1.0);
    let normal = glam::Vec3::new(0.0, 0.0, -1.0);
    // reflect(I, N) = I - 2 * dot(I, N) * N
    let reflected = view_dir - 2.0 * view_dir.dot(normal) * normal;
    let expected = glam::Vec3::new(0.0, 0.0, 1.0);
    assert!(
        (reflected - expected).length() < 1e-6,
        "expected {expected}, got {reflected}"
    );
}

#[test]
fn ssr_builds_trace_passes_before_lighting() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();

    // Provide the inputs that SSR reads
    graph.add_pass("deferred_lighting", |b| {
        b.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
    });
    graph.add_compute_pass("depth_copy", |b| {
        b.write_color("depth_linear", acacia_rhi::TextureFormat::R32Float);
    });
    graph.add_pass("gbuffer", |b| {
        b.write_color("normal", acacia_rhi::TextureFormat::Rgba16Uint);
        b.write_color("metallic_roughness", acacia_rhi::TextureFormat::Rg16Uint);
    });

    let before = graph.pass_count();
    acacia_render::engine::run_feature_passes(&AcaciaSsrFeature::new(), &mut graph, &world);
    // The HiZ and radiance trace are the only pre-lighting passes.
    assert_eq!(graph.pass_count(), before + 2);
}

#[test]
fn ssr_appears_in_compiled_graph() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();

    // GBuffer writes normal + metallic_roughness
    graph.add_pass("gbuffer", |b| {
        b.write_color("normal", acacia_rhi::TextureFormat::Rgba16Uint);
        b.write_color("metallic_roughness", acacia_rhi::TextureFormat::Rg16Uint);
        b.write_color("emissive", acacia_rhi::TextureFormat::Rgba16Float);
    });

    // Depth copy
    graph.add_compute_pass("depth_copy", |b| {
        b.read("emissive");
        b.write_color("depth_linear", acacia_rhi::TextureFormat::R32Float);
    });

    acacia_render::engine::run_feature_passes(&AcaciaSsrFeature::new(), &mut graph, &world);
    graph.add_pass("deferred_lighting", |b| {
        b.read("normal");
        b.read("metallic_roughness");
        b.read("depth_linear");
        b.read("ssr_result");
        b.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
    });

    // The display pass reads the ordinary opaque lighting result.
    graph.add_pass("tonemap", |b| {
        b.read("hdr");
        b.write_color("ldr", acacia_rhi::TextureFormat::Rgba8UnormSrgb);
    });

    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    graph.add_pass("blit", |b| {
        b.read("ldr");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert!(names.contains(&"ssr_hiz"));
    assert!(names.contains(&"ssr"));

    let dl_pos = names.iter().position(|&n| n == "deferred_lighting").unwrap();
    let dc_pos = names.iter().position(|&n| n == "depth_copy").unwrap();
    let hiz_pos = names.iter().position(|&n| n == "ssr_hiz").unwrap();
    let ssr_pos = names.iter().position(|&n| n == "ssr").unwrap();
    assert!(dc_pos < hiz_pos, "depth_copy must precede HiZ");
    assert!(hiz_pos < ssr_pos, "HiZ must precede the trace");
    assert!(ssr_pos < dl_pos, "only downstream lighting may read SSR");
}

/// A stand-in for a feature around SSR, which only declares its passes.
struct FrameStep(&'static str, fn(&mut RhiRenderGraph));

impl AcaciaRenderFeature for FrameStep {
    fn id(&self) -> &'static str {
        self.0
    }
    fn name(&self) -> &str {
        self.0
    }
    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
            (self.1)(graph);
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for FrameStep {}

/// Both SSR features in their canonical order: the g-buffer feeds the trace,
/// the trace feeds lighting, diffusion publishes the colour lighting shaded,
/// and tonemapping takes that colour to the output.
fn diffused_frame_pipeline() -> AcaciaRenderer {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(FrameStep("scene", |graph| {
        graph.add_pass("scene", |b| {
            b.write_color("depth_linear", TextureFormat::R32Float);
            b.write_color("normal", TextureFormat::Rgba16Uint);
            b.write_color("metallic_roughness", TextureFormat::Rg16Uint);
        });
    })));
    pipeline.add_feature(Box::new(AcaciaSsrFeature::new()));
    pipeline.add_feature(Box::new(FrameStep("lighting", |graph| {
        graph.add_pass("lighting", |b| {
            b.read("ssr_result");
            b.write_color("hdr", TextureFormat::Rgba16Float);
        });
    })));
    pipeline.add_feature(Box::new(FrameStep("diffusion", |graph| {
        graph.add_pass("diffusion", |b| {
            b.read("hdr");
            b.write_color("sss_hdr", TextureFormat::Rgba16Float);
            b.publish_scene_color("sss_hdr");
        });
    })));
    pipeline.add_feature(Box::new(AcaciaSsrSceneHistoryFeature));
    pipeline.add_feature(Box::new(FrameStep("tonemap", |graph| {
        graph.add_pass("tonemap", |b| {
            b.read("sss_hdr");
            b.write_color("ldr", TextureFormat::Rgba8Unorm);
        });
    })));
    pipeline
}

/// Whether `reader` takes `resource` from `writer` in the compiled graph.
fn feeds(graph: &RhiRenderGraph, compiled: &CompiledGraph, writer: &str, resource: &str, reader: &str) -> bool {
    let id = |name: &str| {
        compiled
            .pass_order
            .iter()
            .find(|pass| graph.pass(pass.value()).unwrap().name() == name)
            .unwrap()
            .value()
    };
    let edge = format!("p{} -> p{} [label=\"{resource}\"];", id(writer), id(reader));
    compiled_to_dot(graph, compiled).lines().any(|line| line.trim() == edge)
}

/// SSR has no same-frame path to the scene colour: it traces the snapshot of
/// the previous frame, so diffusion reaches reflections one frame late, through
/// the kept texture and not through a composite over the published colour.
#[test]
fn reflections_trace_the_scene_colour_published_after_diffusion() {
    const SIZE: (u32, u32) = (32, 32);
    let pipeline = diffused_frame_pipeline();
    let view = ViewKey {
        camera: Some(acacia_core::Entity::new(1, 1)),
        kind: Some(CameraSourceKind::Camera3D),
        target: ViewTarget::Frame(FrameTargetKind::GameView),
    };
    let shape = ViewShape {
        render_size: SIZE,
        output_size: SIZE,
        renderer: None,
    };
    let frame = |store: &mut ViewHistoryStore| {
        let mut world = World::new();
        world.insert_resource(store.begin(view, shape, None, &mut TexturePool::new()));
        world.insert_resource(CurrentRenderView::new(
            None,
            RenderViewSpace::World3D,
            Mat4::IDENTITY,
            Quat::IDENTITY,
            None,
        ));
        prepare_ssr_output(&mut world);
        let mut graph = RhiRenderGraph::new(SIZE.0, SIZE.1);
        pipeline.build_graph(&mut graph, &world);
        graph.set_output("ldr");
        (world, graph)
    };

    let mut store = ViewHistoryStore::default();
    let (world, graph) = frame(&mut store);
    let compiled = graph.compile().unwrap();
    // Nothing in the frame reads the snapshot, so only being kept for the next
    // frame leaves its pass live.
    assert_eq!(
        compiled_pass_names(&graph, &compiled),
        [
            "scene",
            "ssr_hiz",
            "ssr",
            "lighting",
            "diffusion",
            "ssr_scene_history",
            "tonemap"
        ]
    );
    assert_eq!(graph.scene_color(), "sss_hdr");
    assert!(feeds(&graph, &compiled, "ssr", "ssr_result", "lighting"));
    assert!(feeds(&graph, &compiled, "diffusion", "sss_hdr", "ssr_scene_history"));
    assert!(!feeds(&graph, &compiled, "lighting", "hdr", "ssr_scene_history"));
    assert_eq!(graph.imported_texture("ssr_source_previous"), None);

    // What the frame's passes record once they have encoded on the GPU. The
    // rendered regressions cover that recording; the sentinel stands for the
    // texture the graph kept.
    let attempt = SsrTemporalState::attempt(&world, &graph).unwrap();
    for producer in [SsrProducer::DepthCopy, SsrProducer::GBuffer, SsrProducer::Subsurface] {
        SsrTemporalState::producer_attempt(&world, &graph, producer)
            .unwrap()
            .producer_encoded(producer);
    }
    attempt.mark_encoded(HIZ_ENCODED | TRACE_ENCODED | HISTORY_ENCODED);
    let kept = GpuTextureId::PLACEHOLDER;
    world
        .get_resource::<CurrentViewHistory>()
        .unwrap()
        .state()
        .get::<SsrTemporalState>()
        .unwrap()
        .record_source(&attempt, kept, SIZE.0, SIZE.1);
    store.keep(view, vec![("ssr_scene_color".into(), kept)], &mut TexturePool::new());
    store.end_frame(&mut TexturePool::new());

    let (_, graph) = frame(&mut store);
    let compiled = graph.compile().unwrap();
    assert_eq!(graph.imported_texture("ssr_source_previous"), Some(kept));
    let source = graph.resource_id("ssr_source_previous").unwrap();
    assert_eq!(
        compiled_pass_names(&graph, &compiled)[compiled.resource_lifetimes[&source].last_use],
        "ssr"
    );
}

fn ssr_input_graph(width: u32, height: u32) -> RhiRenderGraph {
    let mut graph = RhiRenderGraph::new(width, height);
    graph.add_compute_pass("depth_copy", |b| {
        b.write_color("depth_linear", TextureFormat::R32Float);
    });
    graph.add_pass("gbuffer", |b| {
        b.write_color("normal", TextureFormat::Rgba16Uint);
        b.write_color("metallic_roughness", TextureFormat::Rg16Uint);
    });
    graph
}

fn ssr_view_world(store: &mut ViewHistoryStore, key: ViewKey, size: (u32, u32)) -> World {
    let shape = ViewShape {
        render_size: size,
        output_size: size,
        renderer: None,
    };
    let mut world = World::new();
    world.insert_resource(store.begin(key, shape, None, &mut TexturePool::new()));
    world.insert_resource(CurrentRenderView::new(
        None,
        RenderViewSpace::World3D,
        Mat4::IDENTITY,
        Quat::IDENTITY,
        None,
    ));
    world
}

#[test]
fn ssr_temporal_resolve_requires_both_history_and_unimported_source_frame() {
    const SIZE: (u32, u32) = (64, 64);
    let view = ViewKey {
        camera: Some(acacia_core::Entity::new(9, 1)),
        kind: Some(CameraSourceKind::Camera3D),
        target: ViewTarget::Frame(FrameTargetKind::GameView),
    };
    let mut store = ViewHistoryStore::default();
    let kept = GpuTextureId::PLACEHOLDER;

    // Seed the previous frame's kept scene colour source without private history.
    let first = ssr_view_world(&mut store, view, SIZE);
    let history = first.get_resource::<CurrentViewHistory>().unwrap();
    history
        .state()
        .get_or_default::<SsrTemporalState>()
        .seed_source(SsrSourceFrame {
            frame: history.frame_index(),
            handle: kept,
            width: SIZE.0,
            height: SIZE.1,
            pre_exposure: 1.0,
            view_proj: Mat4::IDENTITY,
        });
    store.keep(view, vec![("ssr_scene_color".into(), kept)], &mut TexturePool::new());
    store.end_frame(&mut TexturePool::new());

    let no_history = ssr_view_world(&mut store, view, SIZE);
    let mut graph = ssr_input_graph(SIZE.0, SIZE.1);
    acacia_render::engine::run_feature_passes(&AcaciaSsrFeature::new(), &mut graph, &no_history);
    assert_eq!(pass_names(&graph), ["depth_copy", "gbuffer", "ssr_hiz", "ssr"]);
    assert_eq!(graph.pass(2).unwrap().kind(), PassKind::Compute);
    assert_eq!(graph.pass(3).unwrap().kind(), PassKind::Compute);
    assert_eq!(graph.imported_texture("ssr_source_previous"), Some(kept));
    assert!(graph.has_resource("ssr_result"));
    assert!(!graph.has_resource("ssr_trace"));

    // Seed private history too, but block importing `ssr_source_previous`.
    let state = no_history
        .get_resource::<CurrentViewHistory>()
        .unwrap()
        .state()
        .get::<SsrTemporalState>()
        .unwrap();
    state.seed_history(SIZE.0, SIZE.1);
    state.seed_source(SsrSourceFrame {
        frame: no_history.get_resource::<CurrentViewHistory>().unwrap().frame_index(),
        handle: kept,
        width: SIZE.0,
        height: SIZE.1,
        pre_exposure: 1.0,
        view_proj: Mat4::IDENTITY,
    });
    store.keep(view, vec![("ssr_scene_color".into(), kept)], &mut TexturePool::new());
    store.end_frame(&mut TexturePool::new());

    let blocked_world = ssr_view_world(&mut store, view, SIZE);
    let mut blocked_graph = ssr_input_graph(SIZE.0, SIZE.1);
    blocked_graph.import_texture("ssr_source_previous", kept);
    acacia_render::engine::run_feature_passes(&AcaciaSsrFeature::new(), &mut blocked_graph, &blocked_world);
    assert_eq!(pass_names(&blocked_graph), ["depth_copy", "gbuffer", "ssr_hiz", "ssr"]);
    assert!(!blocked_graph.has_resource("ssr_trace"));
}

#[test]
fn ssr_build_requires_hiz_trace_history_and_optional_resolve_stages() {
    const SIZE: (u32, u32) = (32, 32);
    let pipeline = diffused_frame_pipeline();
    let view = ViewKey {
        camera: Some(acacia_core::Entity::new(10, 1)),
        kind: Some(CameraSourceKind::Camera3D),
        target: ViewTarget::Frame(FrameTargetKind::GameView),
    };
    let mut store = ViewHistoryStore::default();
    let result_tex = GpuTextureId::from_parts(7, 1).unwrap();
    let kept = GpuTextureId::PLACEHOLDER;

    // Frame 1 (non-temporal): `ssr_hiz`, `ssr`, and `history` are required; `resolve` is not.
    let mut world = ssr_view_world(&mut store, view, SIZE);
    prepare_ssr_output(&mut world);
    let mut graph = RhiRenderGraph::new(SIZE.0, SIZE.1);
    pipeline.build_graph(&mut graph, &world);
    for producer in [SsrProducer::DepthCopy, SsrProducer::GBuffer, SsrProducer::Subsurface] {
        SsrTemporalState::producer_attempt(&world, &graph, producer)
            .unwrap()
            .producer_encoded(producer);
    }
    let attempt = SsrTemporalState::attempt(&world, &graph).unwrap();
    attempt.record_result(result_tex);
    assert!(!attempt.result_ready(result_tex));
    attempt.mark_encoded(HIZ_ENCODED);
    assert!(!attempt.result_ready(result_tex));
    attempt.mark_encoded(TRACE_ENCODED);
    assert!(attempt.result_ready(result_tex));

    let state = world
        .get_resource::<CurrentViewHistory>()
        .unwrap()
        .state()
        .get::<SsrTemporalState>()
        .unwrap();
    state.seed_history(SIZE.0, SIZE.1);
    state.record_source(&attempt, kept, SIZE.0, SIZE.1);
    store.keep(view, vec![("ssr_scene_color".into(), kept)], &mut TexturePool::new());
    store.end_frame(&mut TexturePool::new());

    // Frame 2 (temporal): `ssr_temporal` runs and `RESOLVE_ENCODED` is also required.
    let mut world = ssr_view_world(&mut store, view, SIZE);
    prepare_ssr_output(&mut world);
    let mut graph = RhiRenderGraph::new(SIZE.0, SIZE.1);
    pipeline.build_graph(&mut graph, &world);
    assert!(pass_names(&graph).contains(&"ssr_temporal"));
    for producer in [SsrProducer::DepthCopy, SsrProducer::GBuffer, SsrProducer::Subsurface] {
        SsrTemporalState::producer_attempt(&world, &graph, producer)
            .unwrap()
            .producer_encoded(producer);
    }
    let attempt = SsrTemporalState::attempt(&world, &graph).unwrap();
    attempt.mark_encoded(HIZ_ENCODED | TRACE_ENCODED);
    attempt.record_result(result_tex);
    assert!(!attempt.result_ready(result_tex));
    attempt.mark_encoded(RESOLVE_ENCODED);
    assert!(attempt.result_ready(result_tex));
}
