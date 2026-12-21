use super::*;
use acacia_gpu::GpuTextureId;
use acacia_render::debug::{compiled_pass_names, pass_names, to_dot};
use acacia_rhi::TextureFormat;

#[test]
fn composite_feature_requires_ldr_and_produces_frame_target() {
    let feature = AcaciaCompositeFeature;
    assert!(feature.requires().contains(&PipelineSlot::Color("ldr".into())));
    assert!(
        feature
            .produces()
            .contains(&PipelineSlot::Color(acacia_render::FRAME_TARGET_GRAPH_OUTPUT.into()))
    );
}

#[test]
fn composite_output_rect_stays_native_when_render_extent_is_scaled() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.set_viewport_rect(0, 0, 960, 540);
    graph.set_native_output_rect(0, 0, 1920, 1080);

    assert_eq!(composite_output_rect(&graph), (0, 0, 1920, 1080));
}

#[test]
fn composite_builds_pass_reading_ldr_and_writing_swapchain() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_pass("tonemap", |b| {
        b.write_color("ldr", TextureFormat::Rgba8UnormSrgb);
    });
    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    graph.set_output("swapchain");

    AcaciaCompositeFeature.build(&mut graph, &World::new());

    assert_eq!(pass_names(&graph), ["tonemap", "composite"]);
    let dot = to_dot(&graph);
    assert!(dot.contains("p0 -> p1 [label=\"ldr\"];"), "unexpected dot:\n{dot}");
    let compiled = graph.compile().expect("graph should compile");
    assert_eq!(compiled_pass_names(&graph, &compiled), ["tonemap", "composite"]);
}

#[test]
fn composite_prefers_anti_aliased_ldr_when_present() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_pass("tonemap", |b| {
        b.write_color("ldr", TextureFormat::Rgba8UnormSrgb);
    });
    graph.add_pass("anti_aliasing", |b| {
        b.read("ldr");
        b.write_color("anti_aliased_ldr", TextureFormat::Rgba8UnormSrgb);
    });
    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    graph.set_output("swapchain");

    AcaciaCompositeFeature.build(&mut graph, &World::new());

    let dot = to_dot(&graph);
    assert!(
        dot.contains("p1 -> p2 [label=\"anti_aliased_ldr\"];"),
        "unexpected dot:\n{dot}"
    );
    assert!(!dot.contains("p0 -> p2 [label=\"ldr\"];"), "unexpected dot:\n{dot}");
    let compiled = graph.compile().expect("graph should compile");
    assert_eq!(
        compiled_pass_names(&graph, &compiled),
        ["tonemap", "anti_aliasing", "composite"]
    );
}
