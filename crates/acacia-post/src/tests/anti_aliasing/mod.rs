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
fn none_anti_aliasing_stays_active_for_runtime_override_and_skips_output() {
    let feature = AcaciaAntiAliasingFeature::with_config(AntiAliasingConfig {
        mode: AntiAliasingMode::None,
        ..Default::default()
    });
    assert!(feature.is_active());
    assert!(!feature.draws_in_output(&World::new()));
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
    assert!(feature.is_active());
    assert!(!feature.draws_in_output(&acacia_ecs::World::new()));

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
    assert!(feature.draws_in_output(&acacia_ecs::World::new()));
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

struct HdrSourceStub;

impl AcaciaRenderFeature for HdrSourceStub {
    fn id(&self) -> &'static str {
        "test::hdr_source"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::Opaques)
    }

    fn name(&self) -> &str {
        "HDR Source"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, _| {
            graph.add_pass("hdr_source", |b| {
                b.write_color("hdr", TextureFormat::Rgba16Float);
            });
        });
    }
}

impl NativeRenderFeature for HdrSourceStub {
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color("hdr".into())]
    }
}

#[test]
fn anti_aliasing_authored_as_none_switches_on_at_runtime() {
    let mut pipeline = acacia_render::AcaciaRenderer::new();
    pipeline.add_feature(Box::new(HdrSourceStub));
    pipeline.add_feature(Box::new(crate::AcaciaTonemapFeature::new()));
    pipeline.add_feature(Box::new(AcaciaAntiAliasingFeature::with_config(AntiAliasingConfig {
        mode: AntiAliasingMode::None,
        ..Default::default()
    })));
    pipeline.add_feature(Box::new(crate::AcaciaCompositeFeature));
    pipeline
        .validate()
        .expect("a renderer with tonemap satisfies anti-aliasing's ldr requirement");

    let passes = |pipeline: &acacia_render::AcaciaRenderer, world: &World| {
        let mut graph = RhiRenderGraph::new(64, 64);
        graph.import_texture(acacia_render::FRAME_TARGET_GRAPH_OUTPUT, GpuTextureId::PLACEHOLDER);
        graph.set_output(acacia_render::FRAME_TARGET_GRAPH_OUTPUT);
        pipeline.build_graph(&mut graph, world);
        let compiled = graph.compile().expect("graph should compile");
        compiled_pass_names(&graph, &compiled)
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };

    let mut world = World::new();
    world.insert_resource(AntiAliasing::default());

    let default_passes = passes(&pipeline, &world);
    assert!(
        !default_passes.iter().any(|name| name == "anti_aliasing"),
        "authored None stays off when runtime AntiAliasing is unset: {default_passes:?}"
    );
    assert!(default_passes.iter().any(|name| name == "composite"));

    let mut options = AntiAliasing::default();
    options.set_mode(Some(AntiAliasingMode::Fxaa));
    world.insert_resource(options);
    let enabled_passes = passes(&pipeline, &world);
    let aa_pos = enabled_passes
        .iter()
        .position(|name| name == "anti_aliasing")
        .unwrap_or_else(|| panic!("runtime Fxaa must schedule anti_aliasing: {enabled_passes:?}"));
    let composite_pos = enabled_passes
        .iter()
        .position(|name| name == "composite")
        .expect("composite pass must run");
    assert!(aa_pos < composite_pos);

    options.set_mode(Some(AntiAliasingMode::None));
    world.insert_resource(options);
    let off_passes = passes(&pipeline, &world);
    assert!(
        !off_passes.iter().any(|name| name == "anti_aliasing"),
        "runtime None must turn anti_aliasing back off: {off_passes:?}"
    );

    world.insert_resource(AntiAliasing::default());
    let mut overrides = acacia_render::CameraRenderOverrides::default();
    overrides.set_feature_setting("acacia::anti_aliasing", "mode", SettingValue::Enum(1));
    world.insert_resource(acacia_render::engine::CurrentCameraRenderOverrides(overrides));
    let camera_on_passes = passes(&pipeline, &world);
    assert!(
        camera_on_passes.iter().any(|name| name == "anti_aliasing"),
        "camera override mode=Fxaa must schedule anti_aliasing on a renderer authored with None: {camera_on_passes:?}"
    );

    options.set_mode(Some(AntiAliasingMode::Fxaa));
    world.insert_resource(options);
    let mut overrides = acacia_render::CameraRenderOverrides::default();
    overrides.set_feature_setting("acacia::anti_aliasing", "mode", SettingValue::Enum(0));
    world.insert_resource(acacia_render::engine::CurrentCameraRenderOverrides(overrides));
    let camera_off_passes = passes(&pipeline, &world);
    assert!(
        !camera_off_passes.iter().any(|name| name == "anti_aliasing"),
        "camera override mode=None must suppress runtime Fxaa: {camera_off_passes:?}"
    );

    world.remove_resource::<acacia_render::engine::CurrentCameraRenderOverrides>();
    assert!(pipeline.set_feature_enabled("acacia::anti_aliasing", false));
    let disabled_passes = passes(&pipeline, &world);
    assert!(
        !disabled_passes.iter().any(|name| name == "anti_aliasing"),
        "runtime Fxaa must not run when the feature entry itself is disabled: {disabled_passes:?}"
    );
}
