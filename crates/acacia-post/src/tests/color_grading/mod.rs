use super::*;
use acacia_gpu::GpuTextureId;
use acacia_render::debug::compiled_pass_names;
use acacia_render::engine::{NativeRenderFeature, RhiRenderGraph};
use acacia_render::filters::{ColorMatrixAlphaMode, ColorMatrixUniform};

#[test]
fn color_grading_requires_and_produces_hdr() {
    let feature = AcaciaColorGradingFeature::new();
    assert_eq!(feature.requires(), vec![PipelineSlot::Color("hdr".into())]);
    assert_eq!(feature.produces(), vec![PipelineSlot::Color("color_graded_hdr".into())]);
}

#[test]
fn color_grading_id_name_and_config_are_stable() {
    let feature = AcaciaColorGradingFeature::new();
    assert_eq!(feature.id(), "acacia::color_grading");
    assert_eq!(feature.name(), "Color Grading");
    assert!(!feature.description().is_empty());
    assert_eq!(feature.config().mode, ColorGradingMode::Simple);
}

#[test]
fn off_color_grading_is_inactive() {
    let feature = AcaciaColorGradingFeature::with_config(ColorGradingConfig {
        mode: ColorGradingMode::Off,
        ..Default::default()
    });
    assert!(!feature.is_active());
}

#[test]
fn color_grading_settings_are_bounded() {
    let settings = ColorGradingSettings::from_config(ColorGradingConfig {
        post_exposure: 20.0,
        contrast: 8.0,
        saturation: -1.0,
        temperature: -2.0,
        tint: 2.0,
        ..Default::default()
    });
    assert_eq!(settings.post_exposure, 10.0);
    assert_eq!(settings.contrast, 4.0);
    assert_eq!(settings.saturation, 0.0);
    assert_eq!(settings.temperature, -1.0);
    assert_eq!(settings.tint, 1.0);
}

#[test]
fn color_grading_builds_expected_pass_names() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();

    graph.add_pass("lighting", |b| {
        b.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
    });
    acacia_render::engine::run_feature_passes(&AcaciaColorGradingFeature::new(), &mut graph, &world);

    let names = acacia_render::debug::pass_names(&graph);
    assert!(names.contains(&"color_grading"));
    assert!(!names.contains(&"color_grading_resolve"));
}

#[test]
fn color_grading_passes_survive_when_hdr_is_consumed() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();

    graph.add_pass("lighting", |b| {
        b.write_color("hdr", acacia_rhi::TextureFormat::Rgba16Float);
    });
    acacia_render::engine::run_feature_passes(&AcaciaColorGradingFeature::new(), &mut graph, &world);
    graph.add_pass("tonemap", |b| {
        b.read("color_graded_hdr");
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
    let grade = names.iter().position(|&name| name == "color_grading").unwrap();
    let tonemap = names.iter().position(|&name| name == "tonemap").unwrap();

    assert!(grade < tonemap);
}

#[test]
fn color_grading_gpu_param_layout_is_uniform_aligned() {
    assert_eq!(std::mem::size_of::<ColorMatrixUniform>() % 16, 0);
    let spec = ColorMatrixSpec::color_grading(1.0, 0.5, -0.25, 1.5, 0.8);
    assert_eq!(spec.alpha_mode, ColorMatrixAlphaMode::HdrStraight);
    assert!((spec.rows[0][0] - 2.0 * 1.06 * 1.5).abs() < 1e-6);
    assert!((spec.rows[0][3] - 0.18 * (1.0 - 1.5)).abs() < 1e-6);
    assert_eq!(spec.saturation, 0.8);
}

#[test]
fn color_grading_setters_keep_what_they_are_given() {
    let mut feature = AcaciaColorGradingFeature::new();
    feature.set_mode(ColorGradingMode::Off);
    feature.set_post_exposure(-2.0);
    feature.set_contrast(1.5);
    feature.set_saturation(0.5);
    feature.set_temperature(0.25);
    feature.set_tint(-0.75);
    assert_eq!(feature.mode(), ColorGradingMode::Off);
    assert_eq!(
        (
            feature.post_exposure(),
            feature.contrast(),
            feature.saturation(),
            feature.temperature(),
            feature.tint()
        ),
        (-2.0, 1.5, 0.5, 0.25, -0.75)
    );

    let view = feature.view_config(&acacia_ecs::World::new());
    assert_eq!(view.mode, ColorGradingMode::Off);
    assert_eq!(
        (
            view.post_exposure,
            view.contrast,
            view.saturation,
            view.temperature,
            view.tint
        ),
        (-2.0, 1.5, 0.5, 0.25, -0.75)
    );
}

#[test]
fn color_grading_setters_ignore_a_value_that_is_not_finite() {
    let mut feature = AcaciaColorGradingFeature::new();
    feature.set_post_exposure(f32::NAN);
    feature.set_contrast(f32::INFINITY);
    feature.set_saturation(f32::NEG_INFINITY);
    feature.set_temperature(f32::NAN);
    feature.set_tint(f32::INFINITY);
    assert_eq!(
        (
            feature.post_exposure(),
            feature.contrast(),
            feature.saturation(),
            feature.temperature(),
            feature.tint()
        ),
        (0.0, 1.0, 1.0, 0.0, 0.0)
    );
}
