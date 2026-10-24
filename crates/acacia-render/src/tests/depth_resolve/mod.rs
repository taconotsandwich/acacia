use std::sync::Arc;

use acacia_gpu::{
    BindGroupStore, BufferPool, BufferStore, PipelineCache, SamplerCache, TextureFormat,
    TextureHandle, TexturePool, TextureStore,
};

use crate::error::RenderGraphError;
use crate::graph::RenderGraph;
use crate::timestamp_test_support::Fixture;

/// Draws "depth", samples it twice, draws over it, then samples it again.
fn sampled_depth_graph(sample_count: u32) -> RenderGraph {
    let mut graph = RenderGraph::new(64, 64);
    graph.set_sample_count(sample_count);
    graph.add_pass("opaque", |b| {
        b.write_color("hdr", TextureFormat::Rgba16Float);
        b.write_depth("depth", TextureFormat::Depth32Float);
    });
    graph.add_pass("probe1", |b| {
        b.read("depth");
        b.read("hdr");
        b.write_color("a", TextureFormat::Rgba16Float);
    });
    graph.add_pass("probe2", |b| {
        b.read("depth");
        b.read("a");
        b.write_color("b", TextureFormat::Rgba16Float);
    });
    graph.add_pass("overlay", |b| {
        b.read("b");
        b.read_depth("depth");
        b.write_color("c", TextureFormat::Rgba16Float);
    });
    graph.import_texture("swap", TextureHandle::PLACEHOLDER);
    graph.add_pass("probe3", |b| {
        b.read("depth");
        b.read("c");
        b.write_to("swap");
    });
    graph.set_output("swap");
    graph
}

/// The passes resolved before, by name.
fn resolved_before(graph: &RenderGraph) -> Vec<String> {
    let compiled = graph.compile().unwrap();
    let depth = graph.resource_names["depth"];
    compiled
        .depth_resolves
        .iter()
        .map(|&(position, resource)| {
            assert_eq!(resource, depth);
            graph.passes[compiled.pass_order[position].0 as usize]
                .name
                .clone()
        })
        .collect()
}

#[test]
fn a_pass_sampling_multisampled_depth_resolves_it_first() {
    let graph = sampled_depth_graph(4);
    assert!(resolved_before(&graph)
        .first()
        .is_some_and(|pass| pass == "probe1"));
}

#[test]
fn single_sampled_depth_needs_no_resolve() {
    assert!(resolved_before(&sampled_depth_graph(1)).is_empty());
}

#[test]
fn samplers_share_a_resolve_until_a_pass_draws_into_depth_again() {
    assert_eq!(
        resolved_before(&sampled_depth_graph(4)),
        ["probe1", "probe3"]
    );
}

/// As the deferred lighting does under multisampling: the pass depth tests
/// against the multisampled depth and samples its resolve.
#[test]
fn a_pass_sampling_the_depth_it_draws_over_resolves_it_first() {
    let mut graph = RenderGraph::new(64, 64);
    graph.set_sample_count(4);
    graph.add_pass("opaque", |b| {
        b.write_color("hdr", TextureFormat::Rgba16Float);
        b.write_depth("depth", TextureFormat::Depth32Float);
    });
    graph.import_texture("swap", TextureHandle::PLACEHOLDER);
    graph.add_pass("lighting", |b| {
        b.read("hdr");
        b.read("depth");
        b.read_depth("depth");
        b.write_to("swap");
    });
    graph.set_output("swap");
    assert_eq!(resolved_before(&graph), ["lighting"]);
}

#[test]
fn compile_cached_plans_again_when_the_sample_count_changes() {
    let mut graph = sampled_depth_graph(1);
    let single = graph.compile_cached().unwrap();
    assert!(single.depth_resolves.is_empty());

    graph.set_sample_count(4);
    let multi = graph.compile_cached().unwrap();
    assert!(!Arc::ptr_eq(&single, &multi));
    assert_eq!(multi.depth_resolves.len(), 2);
}

#[test]
fn sampling_multisampled_depth_without_a_resolve_fails_to_execute() {
    let fixture = Fixture::new();
    let mut graph = sampled_depth_graph(4);
    let result = graph.execute(
        &fixture.gpu,
        &mut TexturePool::new(),
        &mut BufferPool::new(),
        &mut TextureStore::new(),
        &mut BufferStore::new(),
        &PipelineCache::new(),
        &BindGroupStore::new(),
        &SamplerCache::new(),
    );
    assert!(
        matches!(&result, Err(RenderGraphError::DepthResolveUnavailable(name)) if name == "depth"),
        "{result:?}"
    );
}

/// As the deferred lighting does with the G-buffer model: a render pass
/// cannot resolve an integer target, so the pass sampling it resolves it
/// from the nearest depth sample first, while the float target beside it
/// resolves in the pass that draws it.
#[test]
fn a_pass_sampling_a_multisampled_integer_target_resolves_it_first() {
    let mut graph = RenderGraph::new(64, 64);
    graph.set_sample_count(4);
    graph.add_pass("gbuffer", |b| {
        b.write_color("albedo", TextureFormat::Rgba8Unorm);
        b.write_color("model", TextureFormat::Rgba8Uint);
        b.write_depth("depth", TextureFormat::Depth32Float);
    });
    graph.import_texture("swap", TextureHandle::PLACEHOLDER);
    graph.add_pass("lighting", |b| {
        b.read("albedo");
        b.read("model");
        b.write_to("swap");
    });
    graph.set_output("swap");
    let compiled = graph.compile().unwrap();
    let resolves: Vec<_> = compiled
        .depth_resolves
        .iter()
        .map(|&(position, resource)| {
            (
                graph.passes[compiled.pass_order[position].0 as usize]
                    .name
                    .as_str(),
                graph.resources[resource.0 as usize].name.as_str(),
            )
        })
        .collect();
    assert_eq!(resolves, [("lighting", "model")]);
}
