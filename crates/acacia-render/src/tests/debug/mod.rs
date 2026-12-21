use super::*;
use crate::error::RenderGraphError;
use acacia_gpu::GpuTextureId;

fn test_graph() -> RhiRenderGraph {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_pass("gbuffer", |b| {
        b.write_color("albedo", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("lighting", |b| {
        b.read("albedo");
        b.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("composite", |b| {
        b.read("hdr");
        b.write_to("swap");
    });
    graph.set_output("swap");
    graph
}

#[test]
fn to_dot_contains_pass_names() {
    let graph = test_graph();
    let dot = to_dot(&graph);
    assert!(dot.contains("gbuffer"));
    assert!(dot.contains("lighting"));
    assert!(dot.contains("composite"));
    assert!(dot.contains("digraph"));
}

#[test]
fn compile_rejects_orphan_before_compiled_dot_export() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_pass("live", |b| {
        b.write_color("color", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("dead", |b| {
        b.write_color("unused", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("out", |b| {
        b.read("color");
        b.write_to("swap");
    });
    graph.set_output("swap");

    assert!(matches!(
        graph.compile(),
        Err(RenderGraphError::OrphanWriter { pass, resource })
            if pass == "dead" && resource == "unused"
    ));
}

#[test]
fn pass_names_returns_all() {
    let graph = test_graph();
    let names = pass_names(&graph);
    assert_eq!(names, vec!["gbuffer", "lighting", "composite"]);
}

#[test]
fn compile_rejects_orphan_before_compiled_pass_names() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    graph.add_pass("alive", |b| {
        b.write_color("color", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.add_pass("dead_pass", |b| {
        b.write_color("no_one_reads", acacia_rhi::TextureFormat::Rgba8Unorm);
    });
    graph.import_texture("swap", GpuTextureId::PLACEHOLDER);
    graph.add_pass("final_pass", |b| {
        b.read("color");
        b.write_to("swap");
    });
    graph.set_output("swap");

    assert!(matches!(
        graph.compile(),
        Err(RenderGraphError::OrphanWriter { pass, resource })
            if pass == "dead_pass" && resource == "no_one_reads"
    ));
}
