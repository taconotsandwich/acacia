use super::*;
use acacia_gpu::GpuTextureId;
use acacia_render::debug::compiled_pass_names;
use acacia_render::engine::{NativeRenderFeature, RhiRenderGraph};
use acacia_render::feature::PipelineSlot;

#[test]
fn depth_copy_requires_scene_depth() {
    let feature = AcaciaDepthCopyFeature;
    let requires = feature.requires();
    assert_eq!(requires.len(), 1);
    assert!(requires.contains(&PipelineSlot::Depth("depth".into())));
}

#[test]
fn depth_copy_produces_depth_linear() {
    let feature = AcaciaDepthCopyFeature;
    let produces = feature.produces();
    assert_eq!(produces.len(), 1);
    assert!(produces.contains(&PipelineSlot::Color("depth_linear".into())));
}

#[test]
fn depth_copy_id_and_name() {
    let feature = AcaciaDepthCopyFeature;
    assert_eq!(feature.id(), "acacia::depth_copy");
    assert_eq!(feature.name(), "Depth Copy");
    assert!(!feature.description().is_empty());
}

#[test]
fn depth_copy_builds_compute_pass() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();

    // Provide the depth input that depth_copy reads
    graph.add_pass("gbuffer", |b| {
        b.write_depth("depth", TextureFormat::Depth32Float);
    });

    acacia_render::engine::run_feature_passes(&AcaciaDepthCopyFeature, &mut graph, &world);

    assert_eq!(graph.pass_count(), 2);
}

#[test]
fn depth_copy_appears_in_compiled_graph() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();

    // gbuffer writes depth
    graph.add_pass("gbuffer", |b| {
        b.write_depth("depth", TextureFormat::Depth32Float);
    });

    // depth_copy reads depth, writes depth_linear
    acacia_render::engine::run_feature_passes(&AcaciaDepthCopyFeature, &mut graph, &world);

    // A consumer that reads depth_linear to keep it alive
    graph.add_pass("consumer", |b| {
        b.read("depth_linear");
        b.write_color("final_out", TextureFormat::Rgba8Unorm);
    });

    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    graph.add_pass("blit", |b| {
        b.read("final_out");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert!(names.contains(&"depth_copy"));
    assert!(names.contains(&"gbuffer"));
}
