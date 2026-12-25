use super::*;
use acacia_gpu::GpuTextureId;
use acacia_render::debug::compiled_pass_names;
use acacia_render::engine::{NativeRenderFeature, RhiRenderGraph};
use encase::ShaderSize;

#[test]
fn anti_aliasing_requires_and_produces_ldr() {
    let feature = AcaciaAntiAliasingFeature::new();
    assert_eq!(feature.requires(), vec![PipelineSlot::Color("ldr".into())]);
    assert_eq!(feature.produces(), vec![PipelineSlot::Color("anti_aliased_ldr".into())]);
}

#[test]
fn anti_aliasing_id_name_and_config_are_stable() {
    let feature = AcaciaAntiAliasingFeature::new();
    assert_eq!(feature.id(), "acacia::anti_aliasing");
    assert_eq!(feature.name(), "Anti-Aliasing");
    assert!(!feature.description().is_empty());
    assert_eq!(feature.config().mode, AntiAliasingMode::Fxaa);
}

#[test]
fn none_anti_aliasing_is_inactive() {
    let feature = AcaciaAntiAliasingFeature::with_config(AntiAliasingConfig {
        mode: AntiAliasingMode::None,
        ..Default::default()
    });
    assert!(!feature.is_active());
}

#[test]
fn anti_aliasing_settings_are_bounded() {
    let settings = AntiAliasingSettings::from_config(AntiAliasingConfig {
        quality: 30,
        sharpness: -1.0,
        ..Default::default()
    });
    assert_eq!(settings.quality, 5);
    assert_eq!(settings.sharpness, 0.0);
}

#[test]
fn anti_aliasing_builds_expected_pass_names() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();

    graph.add_pass("tonemap", |b| {
        b.write_color("ldr", TextureFormat::Rgba8UnormSrgb);
    });
    acacia_render::engine::run_feature_passes(&AcaciaAntiAliasingFeature::new(), &mut graph, &world);

    let names = acacia_render::debug::pass_names(&graph);
    assert!(names.contains(&"anti_aliasing"));
    assert!(!names.contains(&"anti_aliasing_resolve"));
}

#[test]
fn anti_aliasing_passes_survive_when_ldr_is_consumed() {
    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();

    graph.add_pass("tonemap", |b| {
        b.write_color("ldr", TextureFormat::Rgba8UnormSrgb);
    });
    acacia_render::engine::run_feature_passes(&AcaciaAntiAliasingFeature::new(), &mut graph, &world);
    graph.import_texture("swapchain", GpuTextureId::PLACEHOLDER);
    graph.add_pass("composite", |b| {
        b.read("anti_aliased_ldr");
        b.write_to("swapchain");
    });
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    let aa = names.iter().position(|&name| name == "anti_aliasing").unwrap();
    let composite = names.iter().position(|&name| name == "composite").unwrap();

    assert!(aa < composite);
}

#[test]
fn anti_aliasing_gpu_param_layout_is_uniform_aligned() {
    assert_eq!(AntiAliasingParamsGpu::SHADER_SIZE.get(), 16);
}

#[test]
fn anti_aliasing_setters_keep_what_its_schema_allows() {
    let mut feature = AcaciaAntiAliasingFeature::new();
    feature.set_mode(AntiAliasingMode::None);
    feature.set_quality(4);
    feature.set_sharpness(0.75);
    assert_eq!(
        (feature.mode(), feature.quality(), feature.sharpness()),
        (AntiAliasingMode::None, 4, 0.75)
    );
    assert!(!feature.is_active());

    let view = feature.view_config(&acacia_ecs::World::new());
    assert_eq!(
        (view.mode, view.quality, view.sharpness),
        (AntiAliasingMode::None, 4, 0.75)
    );

    feature.set_sharpness(f32::NAN);
    assert_eq!(feature.sharpness(), 0.75);
    feature.set_sharpness(-1.0);
    assert_eq!(feature.sharpness(), 0.0);
    feature.set_mode(AntiAliasingMode::Fxaa);
    assert!(feature.is_active());
}

#[test]
fn the_worlds_anti_aliasing_mode_replaces_the_renderers_under_the_cameras() {
    let feature = AcaciaAntiAliasingFeature::new();
    let mut world = acacia_ecs::World::new();
    world.insert_resource(AntiAliasing::default());
    assert_eq!(feature.view_config(&world).mode, AntiAliasingMode::Fxaa);

    let mut options = AntiAliasing::default();
    options.set_mode(Some(AntiAliasingMode::None));
    assert_eq!(options.mode(), Some(AntiAliasingMode::None));
    world.insert_resource(options);
    assert_eq!(feature.view_config(&world).mode, AntiAliasingMode::None);

    let mut overrides = acacia_render::CameraRenderOverrides::default();
    overrides.set_feature_setting("acacia::anti_aliasing", "mode", SettingValue::Enum(1));
    world.insert_resource(acacia_render::engine::CurrentCameraRenderOverrides(overrides));
    assert_eq!(feature.view_config(&world).mode, AntiAliasingMode::Fxaa);

    let mut options = AntiAliasing::default();
    options.set_mode(None);
    assert_eq!(options, AntiAliasing::default());
}
