use super::*;
use acacia_gpu::GpuTextureId;
use acacia_render::debug::compiled_pass_names;
use acacia_render::engine::NativeRenderFeature;
use acacia_render::filters::SeparableBlurUniform;
use encase::ShaderSize;

#[test]
fn bloom_requires_hdr_and_produces_hdr_and_result() {
    let feature = AcaciaBloomFeature::new();
    assert_eq!(feature.requires(), vec![PipelineSlot::Color("hdr".into())]);
    assert!(feature.produces().contains(&PipelineSlot::Color("bloomed_hdr".into())));
    assert!(feature.produces().contains(&PipelineSlot::Color("bloom_result".into())));
}

#[test]
fn bloom_id_name_and_config_are_stable() {
    let feature = AcaciaBloomFeature::new();
    assert_eq!(feature.id(), "acacia::bloom");
    assert_eq!(feature.name(), "Bloom");
    assert!(!feature.description().is_empty());
    assert!(feature.config().enabled);
    assert_eq!(feature.config().max_iterations, 6);
}

#[test]
fn bloom_settings_are_bounded() {
    let settings = BloomSettings::from_config(BloomConfig {
        threshold: -1.0,
        intensity: -2.0,
        scatter: 2.0,
        max_iterations: 64,
        ..Default::default()
    });
    assert_eq!(settings.threshold, 0.0);
    assert_eq!(settings.intensity, 0.0);
    assert_eq!(settings.scatter, 1.0);
    assert_eq!(settings.blur_radius, MAX_BLUR_RADIUS);
}

#[test]
fn disabled_bloom_is_inactive() {
    let feature = AcaciaBloomFeature::with_config(BloomConfig {
        enabled: false,
        ..Default::default()
    });
    assert!(!feature.is_active());
}

#[test]
fn bloom_builds_expected_pass_names() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();

    graph.add_pass("lighting", |b| {
        b.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
    });
    acacia_render::engine::run_feature_passes(&AcaciaBloomFeature::new(), &mut graph, &world);

    let names = acacia_render::debug::pass_names(&graph);
    assert!(names.contains(&"bloom_prefilter"));
    assert!(names.contains(&"bloom_blur_x"));
    assert!(names.contains(&"bloom_blur"));
    assert!(names.contains(&"bloom_combine"));
    assert!(!names.contains(&"bloom_resolve"));
}

#[test]
fn bloom_passes_survive_when_hdr_is_consumed() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();

    graph.add_pass("lighting", |b| {
        b.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
    });
    acacia_render::engine::run_feature_passes(&AcaciaBloomFeature::new(), &mut graph, &world);
    graph.add_pass("tonemap", |b| {
        b.read("bloomed_hdr");
        b.write_color("ldr", acacia_rhi::TextureFormat::Rgba8UnormSrgb);
    });
    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    graph.add_pass("composite", |b| {
        b.read("ldr");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    let prefilter = names.iter().position(|&name| name == "bloom_prefilter").unwrap();
    let blur_x = names.iter().position(|&name| name == "bloom_blur_x").unwrap();
    let blur = names.iter().position(|&name| name == "bloom_blur").unwrap();
    let combine = names.iter().position(|&name| name == "bloom_combine").unwrap();
    let tonemap = names.iter().position(|&name| name == "tonemap").unwrap();

    assert!(prefilter < blur_x);
    assert!(blur_x < blur);
    assert!(blur < combine);
    assert!(combine < tonemap);
}

#[test]
fn bloom_gpu_param_layouts_are_uniform_aligned() {
    assert_eq!(BloomPrefilterParamsGpu::SHADER_SIZE.get(), 16);
    assert_eq!(std::mem::size_of::<SeparableBlurUniform>() % 16, 0);
    assert_eq!(BloomCombineParamsGpu::SHADER_SIZE.get(), 16);
}

#[test]
fn bloom_setters_keep_the_values_its_schema_allows() {
    let mut feature = AcaciaBloomFeature::new();
    feature.set_threshold(2.5);
    feature.set_intensity(1.25);
    feature.set_scatter(0.25);
    feature.set_max_iterations(3);
    assert_eq!(
        (
            feature.threshold(),
            feature.intensity(),
            feature.scatter(),
            feature.max_iterations()
        ),
        (2.5, 1.25, 0.25, 3)
    );

    feature.set_threshold(-1.0);
    feature.set_intensity(-2.0);
    feature.set_scatter(4.0);
    feature.set_max_iterations(0);
    assert_eq!(
        (
            feature.threshold(),
            feature.intensity(),
            feature.scatter(),
            feature.max_iterations()
        ),
        (0.0, 0.0, 1.0, 1)
    );

    feature.set_scatter(-0.5);
    assert_eq!(feature.scatter(), 0.0);
}

#[test]
fn bloom_setters_ignore_a_value_that_is_not_finite() {
    let mut feature = AcaciaBloomFeature::new();
    feature.set_threshold(2.5);
    feature.set_intensity(1.25);
    feature.set_scatter(0.25);
    feature.set_threshold(f32::NAN);
    feature.set_intensity(f32::INFINITY);
    feature.set_scatter(f32::NEG_INFINITY);
    assert_eq!(
        (feature.threshold(), feature.intensity(), feature.scatter()),
        (2.5, 1.25, 0.25)
    );
}

#[test]
fn bloom_setters_reach_the_view() {
    let mut feature = AcaciaBloomFeature::new();
    feature.set_threshold(2.0);
    feature.set_intensity(0.5);
    feature.set_scatter(0.25);
    feature.set_max_iterations(2);
    let view = feature.view_config(&World::new());
    assert_eq!(
        (view.threshold, view.intensity, view.scatter, view.max_iterations),
        (2.0, 0.5, 0.25, 2)
    );
}
