use acacia_ecs::World;
use acacia_gpu::GpuTextureId;
use acacia_render::debug::{compiled_pass_names, pass_names, to_dot};
use acacia_render::engine::{
    NativeRenderFeature, RhiRenderGraph, render_graph_context_for_output, unwrap_rhi_graph, wrap_rhi_graph,
};
use acacia_rhi::TextureFormat;

use super::*;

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

    assert_eq!(graph.native_output_rect(), (0, 0, 1920, 1080));
}

#[test]
fn composite_builds_pass_reading_ldr_and_writing_swapchain() {
    let mut rhi = RhiRenderGraph::new(1920, 1080);
    rhi.add_pass("tonemap", |b| {
        b.write_color("ldr", TextureFormat::Rgba8UnormSrgb);
    });
    rhi.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    rhi.set_output("swapchain");

    let world = World::new();
    let ctx = render_graph_context_for_output(&rhi, &world);
    let mut graph = wrap_rhi_graph(rhi, Some(&world));
    AcaciaCompositeFeature.add_passes(&mut graph, &ctx);
    let rhi = unwrap_rhi_graph(graph);

    assert_eq!(pass_names(&rhi), ["tonemap", "composite"]);
    let dot = to_dot(&rhi);
    assert!(dot.contains("p0 -> p1 [label=\"ldr\"];"), "unexpected dot:\n{dot}");
    let compiled = rhi.compile().expect("graph should compile");
    assert_eq!(compiled_pass_names(&rhi, &compiled), ["tonemap", "composite"]);
}

#[test]
fn composite_prefers_anti_aliased_ldr_when_present() {
    let mut rhi = RhiRenderGraph::new(1920, 1080);
    rhi.add_pass("tonemap", |b| {
        b.write_color("ldr", TextureFormat::Rgba8UnormSrgb);
    });
    rhi.add_pass("anti_aliasing", |b| {
        b.read("ldr");
        b.write_color("anti_aliased_ldr", TextureFormat::Rgba8UnormSrgb);
    });
    rhi.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    rhi.set_output("swapchain");

    let world = World::new();
    let ctx = render_graph_context_for_output(&rhi, &world);
    let mut graph = wrap_rhi_graph(rhi, Some(&world));
    AcaciaCompositeFeature.add_passes(&mut graph, &ctx);
    let rhi = unwrap_rhi_graph(graph);

    let dot = to_dot(&rhi);
    assert!(
        dot.contains("p1 -> p2 [label=\"anti_aliased_ldr\"];"),
        "unexpected dot:\n{dot}"
    );
    assert!(!dot.contains("p0 -> p2 [label=\"ldr\"];"), "unexpected dot:\n{dot}");
    let compiled = rhi.compile().expect("graph should compile");
    assert_eq!(
        compiled_pass_names(&rhi, &compiled),
        ["tonemap", "anti_aliasing", "composite"]
    );
}
