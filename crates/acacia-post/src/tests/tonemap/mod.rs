use super::*;
use acacia_render::engine::{NativeRenderFeature, RhiRenderGraph};
use encase::ShaderSize;

#[test]
fn tonemap_feature_requires_hdr_produces_ldr() {
    let feature = AcaciaTonemapFeature::new();
    assert!(feature.requires().contains(&PipelineSlot::Color("hdr".into())));
    assert!(feature.produces().contains(&PipelineSlot::Color("ldr".into())));
}

#[test]
fn tonemap_params_gpu_layout() {
    assert_eq!(TonemapParamsGpu::SHADER_SIZE.get(), 16);
}

#[test]
fn tonemap_params_carry_only_the_contrast() {
    let params = tonemap_params(0.75);

    assert_eq!(params.contrast, 0.75);
    assert_eq!(&params.encode()[4..], &[0; 12]);
}

const HDR: acacia_rhi::TextureFormat = acacia_rhi::TextureFormat::Rgba16Float;

/// A scene drawn into `hdr`, then a lens pass that publishes its own scene
/// colour, as depth of field does, which only the scene colour helper finds.
fn scene_through_a_lens() -> RhiRenderGraph {
    let mut graph = RhiRenderGraph::new(64, 64);
    graph.add_pass("lighting", |b| {
        b.write_color("hdr", HDR);
    });
    graph.add_pass("lens", |b| {
        let input = b.read_scene_color();
        b.write_color_sized(
            "lens_hdr",
            HDR,
            ResourceSizing::Matching {
                resource: input,
                scale: 1.0,
            },
        );
        b.publish_scene_color("lens_hdr");
    });
    graph
}

/// Present `ldr` and return the passes that run, in order.
fn passes_that_run(graph: &mut RhiRenderGraph) -> Vec<String> {
    graph.import_texture("swapchain", acacia_gpu::GpuTextureId::PLACEHOLDER);
    graph.add_pass("composite", |b| {
        b.read("ldr");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");
    let compiled = graph.compile().expect("graph should compile");
    acacia_render::debug::compiled_pass_names(graph, &compiled)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

#[test]
fn the_tone_map_reads_the_scene_color_an_earlier_pass_published() {
    let mut graph = scene_through_a_lens();
    acacia_render::engine::run_feature_passes(&AcaciaTonemapFeature::new(), &mut graph, &World::new());

    let passes = passes_that_run(&mut graph);

    assert_eq!(passes, ["lighting", "lens", "tonemap", "composite"]);
}

#[test]
fn bloom_and_grading_carry_the_published_scene_color_to_the_tone_map() {
    let mut graph = scene_through_a_lens();
    let world = World::new();
    acacia_render::engine::run_feature_passes(&crate::AcaciaBloomFeature::new(), &mut graph, &world);
    acacia_render::engine::run_feature_passes(&crate::AcaciaColorGradingFeature::new(), &mut graph, &world);
    acacia_render::engine::run_feature_passes(&AcaciaTonemapFeature::new(), &mut graph, &world);
    assert_eq!(graph.scene_color(), "color_graded_hdr");

    let passes = passes_that_run(&mut graph);

    assert_eq!(
        passes,
        [
            "lighting",
            "lens",
            "bloom_prefilter",
            "bloom_blur_x",
            "bloom_blur",
            "bloom_combine",
            "color_grading",
            "tonemap",
            "composite",
        ]
    );
}

#[test]
fn tonemap_contrast_setter_keeps_what_its_schema_allows() {
    let mut feature = AcaciaTonemapFeature::new();
    feature.set_contrast(1.75);
    assert_eq!(feature.contrast(), 1.75);
    assert_eq!(feature.view_config(&acacia_ecs::World::new()).contrast, 1.75);

    feature.set_contrast(f32::NAN);
    assert_eq!(feature.contrast(), 1.75);
    feature.set_contrast(-1.0);
    assert_eq!(feature.contrast(), 0.0);
}
