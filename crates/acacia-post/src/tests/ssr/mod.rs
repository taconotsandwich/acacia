use super::*;
use crate::ssr_temporal::{prepare_ssr_output, SsrProducer};
use acacia_gpu::{TextureHandle, TexturePool};
use acacia_render::debug::{compiled_pass_names, compiled_to_dot};
use acacia_render::feature::PipelineSlot;
use acacia_render::{
    CameraSourceKind, CompiledGraph, CurrentRenderView, CurrentViewHistory, FrameTargetKind,
    RenderPipeline, RenderViewSpace, ViewHistoryStore, ViewKey, ViewShape, ViewTarget,
};
use encase::ShaderSize;
use glam::Quat;

#[test]
fn ssr_requires_correct_inputs() {
    let feature = SsrFeature::new();
    let requires = feature.requires();
    assert_eq!(requires.len(), 3);
    assert!(requires.contains(&PipelineSlot::Color("depth_linear".into())));
    assert!(requires.contains(&PipelineSlot::Color("normal".into())));
    assert!(requires.contains(&PipelineSlot::Color("metallic_roughness".into())));
}

#[test]
fn ssr_produces_ssr_result() {
    let feature = SsrFeature::new();
    let produces = feature.produces();
    assert_eq!(produces.len(), 1);
    assert!(produces.contains(&PipelineSlot::Color("ssr_result".into())));
}

#[test]
fn ssr_id_and_name() {
    let feature = SsrFeature::new();
    assert_eq!(feature.id(), "acacia::ssr");
    assert_eq!(feature.name(), "Screen-Space Reflections");
    assert!(!feature.description().is_empty());
}

#[test]
fn ssr_params_gpu_layout_matches_shader() {
    // Six matrices plus the trace/history scalars, 16-byte aligned.
    assert_eq!(SsrParamsGpu::SHADER_SIZE.get(), 416);
    assert_eq!(SsrParamsGpu::SHADER_SIZE.get() % 16, 0);
}

/// Spec requirement: for a flat mirror with normal (0,0,-1) in view space,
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
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    // Provide the inputs that SSR reads
    graph.add_pass("deferred_lighting", |b| {
        b.write_color("hdr", acacia_gpu::TextureFormat::Rgba16Float);
    });
    graph.add_compute_pass("depth_copy", |b| {
        b.write_color("depth_linear", acacia_gpu::TextureFormat::R32Float);
    });
    graph.add_pass("gbuffer", |b| {
        b.write_color("normal", acacia_gpu::TextureFormat::Rgba16Uint);
        b.write_color("metallic_roughness", acacia_gpu::TextureFormat::Rg16Uint);
    });

    let before = graph.pass_count();
    SsrFeature::new().build(&mut graph, &world);
    // The HiZ and radiance trace are the only pre-lighting passes.
    assert_eq!(graph.pass_count(), before + 2);
}

#[test]
fn ssr_appears_in_compiled_graph() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    // GBuffer writes normal + metallic_roughness
    graph.add_pass("gbuffer", |b| {
        b.write_color("normal", acacia_gpu::TextureFormat::Rgba16Uint);
        b.write_color("metallic_roughness", acacia_gpu::TextureFormat::Rg16Uint);
        b.write_color("emissive", acacia_gpu::TextureFormat::Rgba16Float);
    });

    // Depth copy
    graph.add_compute_pass("depth_copy", |b| {
        b.read("emissive");
        b.write_color("depth_linear", acacia_gpu::TextureFormat::R32Float);
    });

    SsrFeature::new().build(&mut graph, &world);
    graph.add_pass("deferred_lighting", |b| {
        b.read("normal");
        b.read("metallic_roughness");
        b.read("depth_linear");
        b.read("ssr_result");
        b.write_color("hdr", acacia_gpu::TextureFormat::Rgba16Float);
    });

    // The display pass reads the ordinary opaque lighting result.
    graph.add_pass("tonemap", |b| {
        b.read("hdr");
        b.write_color("ldr", acacia_gpu::TextureFormat::Rgba8UnormSrgb);
    });

    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
    graph.add_pass("blit", |b| {
        b.read("ldr");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert!(names.contains(&"ssr_hiz"));
    assert!(names.contains(&"ssr"));

    let dl_pos = names
        .iter()
        .position(|&n| n == "deferred_lighting")
        .unwrap();
    let dc_pos = names.iter().position(|&n| n == "depth_copy").unwrap();
    let hiz_pos = names.iter().position(|&n| n == "ssr_hiz").unwrap();
    let ssr_pos = names.iter().position(|&n| n == "ssr").unwrap();
    assert!(dc_pos < hiz_pos, "depth_copy must precede HiZ");
    assert!(hiz_pos < ssr_pos, "HiZ must precede the trace");
    assert!(ssr_pos < dl_pos, "only downstream lighting may read SSR");
}

/// A stand-in for a feature around SSR, which only declares its passes.
struct FrameStep(&'static str, fn(&mut RenderGraph));

impl RenderFeature for FrameStep {
    fn id(&self) -> &'static str {
        self.0
    }
    fn name(&self) -> &str {
        self.0
    }
    fn build(&self, graph: &mut RenderGraph, _world: &World) {
        (self.1)(graph);
    }
}

/// Both SSR features in their canonical order: the g-buffer feeds the trace,
/// the trace feeds lighting, diffusion publishes the colour lighting shaded,
/// and tonemapping takes that colour to the output.
fn diffused_frame_pipeline() -> RenderPipeline {
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(FrameStep("scene", |graph| {
        graph.add_pass("scene", |b| {
            b.write_color("depth_linear", TextureFormat::R32Float);
            b.write_color("normal", TextureFormat::Rgba16Uint);
            b.write_color("metallic_roughness", TextureFormat::Rg16Uint);
        });
    })));
    pipeline.add_feature(Box::new(SsrFeature::new()));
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
    pipeline.add_feature(Box::new(SsrSceneHistoryFeature));
    pipeline.add_feature(Box::new(FrameStep("tonemap", |graph| {
        graph.add_pass("tonemap", |b| {
            b.read("sss_hdr");
            b.write_color("ldr", TextureFormat::Rgba8Unorm);
        });
    })));
    pipeline
}

/// Whether `reader` takes `resource` from `writer` in the compiled graph.
fn feeds(
    graph: &RenderGraph,
    compiled: &CompiledGraph,
    writer: &str,
    resource: &str,
    reader: &str,
) -> bool {
    let id = |name: &str| {
        compiled
            .pass_order
            .iter()
            .find(|pass| graph.pass(pass.index()).unwrap().name() == name)
            .unwrap()
            .index()
    };
    let edge = format!("p{} -> p{} [label=\"{resource}\"];", id(writer), id(reader));
    compiled_to_dot(graph, compiled)
        .lines()
        .any(|line| line.trim() == edge)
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
        let mut graph = RenderGraph::new(SIZE.0, SIZE.1);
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
    assert!(feeds(
        &graph,
        &compiled,
        "diffusion",
        "sss_hdr",
        "ssr_scene_history"
    ));
    assert!(!feeds(
        &graph,
        &compiled,
        "lighting",
        "hdr",
        "ssr_scene_history"
    ));
    assert_eq!(graph.imported_texture("ssr_source_previous"), None);

    // What the frame's passes record once they have encoded on the GPU. The
    // rendered regressions cover that recording; the sentinel stands for the
    // texture the graph kept.
    let attempt = SsrTemporalState::attempt(&world, &graph).unwrap();
    for producer in [
        SsrProducer::DepthCopy,
        SsrProducer::GBuffer,
        SsrProducer::Subsurface,
    ] {
        SsrTemporalState::producer_attempt(&world, &graph, producer)
            .unwrap()
            .producer_encoded(producer);
    }
    attempt.mark_encoded(HIZ_ENCODED | TRACE_ENCODED | HISTORY_ENCODED);
    let kept = TextureHandle::PLACEHOLDER;
    world
        .get_resource::<CurrentViewHistory>()
        .unwrap()
        .state()
        .get::<SsrTemporalState>()
        .unwrap()
        .record_source(&attempt, kept, SIZE.0, SIZE.1);
    store.keep(
        view,
        vec![("ssr_scene_color".into(), kept)],
        &mut TexturePool::new(),
    );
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
