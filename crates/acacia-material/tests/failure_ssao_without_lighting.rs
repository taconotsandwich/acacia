//! Failure-mode test: SSAO without a lighting consumer.
//!
//! > Configure a render graph with the `ssao` pass registered but `lighting`
//! > pass absent and assert that `RenderGraph::compile()` returns an error
//! > identifying the unresolved `ao_blurred` reader.
//!
//! The spec scenario is: SSAO is registered (writes `ao_blurred`) but no
//! consumer of `ao_blurred` exists in the graph. [`RenderGraph::compile`]
//! surfaces the dangling resource by name.
//!
//! See `crates/acacia-render/src/compile.rs::compile` and the
//! `OrphanWriter` variant on `RenderGraphError`.

use acacia_ecs::World;
use acacia_gpu::TextureHandle;
use acacia_post::{DepthCopyFeature, SsaoConfig, SsaoFeature};
use acacia_render::debug::compiled_pass_names;
use acacia_render::graph::RenderGraph;
use acacia_render::{RenderFeature, RenderGraphError};

/// Build a graph that registers the SSAO feature (writing `ao_blurred`) and
/// the GBuffer prerequisites SSAO needs, but does NOT register any pass that
/// reads `ao_blurred`. Output is a separate chain so the swapchain target is
/// reachable.
fn build_graph_with_ssao_but_no_lighting() -> RenderGraph {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    // GBuffer-like producer for the depth/normal that SSAO requires.
    graph.add_pass("gbuffer", |b| {
        b.write_color("emissive", wgpu::TextureFormat::Rgba16Float);
        b.write_color("normal", wgpu::TextureFormat::Rgba16Float);
    });
    DepthCopyFeature.build(&mut graph, &world);
    SsaoFeature::with_config(SsaoConfig::default()).build(&mut graph, &world);

    // A separate output chain that does NOT read ao_blurred. This emulates the
    // misconfiguration the spec describes: SSAO is on, but no lighting pass
    // is present to consume its result.
    graph.import_texture("swap", TextureHandle::PLACEHOLDER);
    graph.add_pass("blit", |b| {
        b.read("emissive");
        b.write_to("swap");
    });
    graph.set_output("swap");
    graph
}

/// Spec failure-mode #4: `compile()` must surface the dangling
/// `ao_blurred` writer instead of silently stripping the SSAO chain.
#[test]
fn ssao_without_lighting_reports_orphan_ao_blurred() {
    let graph = build_graph_with_ssao_but_no_lighting();
    match graph.compile() {
        Err(RenderGraphError::OrphanWriter { pass, resource }) => {
            assert_eq!(
                resource, "ao_blurred",
                "spec calls out `ao_blurred` as the unresolved resource"
            );
            assert_eq!(
                pass, "ssao_blur",
                "the dangling resource is written by the terminal SSAO pass"
            );
        }
        Err(other) => panic!("expected OrphanWriter for ao_blurred, got {other:?}"),
        Ok(_) => panic!("compile must reject orphan SSAO writer"),
    }
}

/// Lenient `compile()` keeps its historical behavior: the misconfigured SSAO
/// chain is silently elided so every existing graph consumer is unaffected.
#[test]
fn ssao_without_lighting_lenient_compile_strips_ssao() {
    let graph = build_graph_with_ssao_but_no_lighting();
    let compiled = graph
        .compile()
        .expect("lenient compile preserves silent dead-pass elimination");

    let names = compiled_pass_names(&graph, &compiled);
    assert!(
        !names.contains(&"ssao"),
        "ssao is silently eliminated when nothing reads ao_blurred: {names:?}"
    );
    assert!(
        !names.contains(&"ssao_blur"),
        "ssao_blur is silently eliminated when nothing reads ao_blurred: {names:?}"
    );
}

/// Companion: when the SSAO output IS consumed, the SSAO passes survive. This
/// confirms the elimination is specifically driven by the missing consumer.
#[test]
fn ssao_with_consumer_survives_compilation() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    graph.add_pass("gbuffer", |b| {
        b.write_color("emissive", wgpu::TextureFormat::Rgba16Float);
        b.write_color("normal", wgpu::TextureFormat::Rgba16Float);
    });
    DepthCopyFeature.build(&mut graph, &world);
    SsaoFeature::with_config(SsaoConfig::default()).build(&mut graph, &world);

    // Lighting-like consumer reads ao_blurred -- keeps SSAO live.
    graph.add_pass("lighting_stub", |b| {
        b.read("ao_blurred");
        b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
    });

    graph.import_texture("swap", TextureHandle::PLACEHOLDER);
    graph.add_pass("blit", |b| {
        b.read("hdr");
        b.write_to("swap");
    });
    graph.set_output("swap");

    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert!(names.contains(&"ssao"), "ssao must be live: {names:?}");
    assert!(
        names.contains(&"ssao_blur"),
        "ssao_blur must be live: {names:?}"
    );
}
