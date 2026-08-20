
use super::*;
use acacia_gpu::TextureHandle;
use acacia_render::debug::compiled_pass_names;
use acacia_render::feature::PipelineSlot;

#[test]
fn depth_copy_requires_emissive() {
    let feature = DepthCopyFeature;
    let requires = feature.requires();
    assert_eq!(requires.len(), 1);
    assert!(requires.contains(&PipelineSlot::Color("emissive".into())));
}

#[test]
fn depth_copy_produces_depth_linear() {
    let feature = DepthCopyFeature;
    let produces = feature.produces();
    assert_eq!(produces.len(), 1);
    assert!(produces.contains(&PipelineSlot::Color("depth_linear".into())));
}

#[test]
fn depth_copy_id_and_name() {
    let feature = DepthCopyFeature;
    assert_eq!(feature.id(), "acacia::depth_copy");
    assert_eq!(feature.name(), "Depth Copy");
    assert!(!feature.description().is_empty());
}

#[test]
fn depth_copy_builds_compute_pass() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    // Provide the emissive input that depth_copy reads
    graph.add_pass("gbuffer", |b| {
        b.write_color("emissive", TextureFormat::Rgba16Float);
    });

    DepthCopyFeature.build(&mut graph, &world);

    assert_eq!(graph.pass_count(), 2);
}

#[test]
fn depth_copy_appears_in_compiled_graph() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    // gbuffer writes emissive
    graph.add_pass("gbuffer", |b| {
        b.write_color("emissive", TextureFormat::Rgba16Float);
    });

    // depth_copy reads emissive, writes depth_linear
    DepthCopyFeature.build(&mut graph, &world);

    // A consumer that reads depth_linear to keep it alive
    graph.add_pass("consumer", |b| {
        b.read("depth_linear");
        b.write_color("final_out", TextureFormat::Rgba8Unorm);
    });

    graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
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
