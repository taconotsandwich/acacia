use super::*;
use acacia_rhi::TextureFormat;

#[test]
fn the_render_core_keeps_the_target_settings_set_before_it() {
    let settings = RenderTargetSettings {
        hdr_format: TextureFormat::Rgba32Float,
        sample_count: 4,
        ..RenderTargetSettings::default()
    };
    let mut app = App::new();
    app.add_resource(settings);
    app.add_plugin(RenderCorePlugin);
    assert_eq!(*app.world.resource::<RenderTargetSettings>(), settings);
}

#[test]
fn the_render_core_inserts_the_default_target_settings() {
    let mut app = App::new();
    app.add_plugin(RenderCorePlugin);
    assert_eq!(
        *app.world.resource::<RenderTargetSettings>(),
        RenderTargetSettings::default()
    );
}

#[test]
fn the_render_core_installs_screen_capture_and_keeps_a_readback_registry() {
    let mut readbacks = acacia_gpu::ReadbackRegistry::new();
    let earlier = readbacks.request_pending();
    let mut app = App::new();
    app.add_resource(readbacks);

    app.add_plugin(RenderCorePlugin);

    assert!(!app.world.resource::<crate::ScreenCaptureRequests>().is_waiting());
    assert_eq!(
        app.world.resource::<acacia_gpu::ReadbackRegistry>().status(earlier),
        Some(acacia_gpu::ReadbackStatus::Pending)
    );
}

#[test]
fn the_render_core_installs_default_sort_layers_and_preserves_existing() {
    let mut default_app = App::new();
    default_app.add_plugin(RenderCorePlugin);
    assert_eq!(*default_app.world.resource::<SortLayers>(), SortLayers::defaults());
    assert_eq!(
        *default_app.world.resource::<SortLayerSettings>(),
        SortLayerSettings::default()
    );

    let custom = SortLayers(vec!["Background".into(), "Default".into(), "UI".into()]);
    let mut custom_app = App::new();
    custom_app.add_resource(custom.clone());
    custom_app.add_plugin(RenderCorePlugin);
    assert_eq!(*custom_app.world.resource::<SortLayers>(), custom);
}

#[test]
fn the_render_core_switches_the_quality_level_at_the_start_of_the_next_frame() {
    let id = acacia_core::AssetId::from_stable_name("quality-switch-3d");
    let renderer = crate::AcaciaRendererConfig {
        asset_type: Some("AcaciaRenderer3DAsset".to_string()),
        rendering_path: None,
        isometric_angle: None,
        features: Vec::new(),
    };
    let manifest = acacia_loader::RendererManifest {
        renderers: vec![acacia_loader::BakedRenderer {
            id,
            pipeline: renderer.to_binary().unwrap(),
        }],
        defaults: vec![id],
        quality_levels: vec![acacia_loader::BakedQualityLevel::default()],
    };
    let mut app = App::new();
    app.add_plugin(RenderCorePlugin);
    app.add_resource(crate::AcaciaRenderer::new());
    app.add_resource(crate::config::RenderFeatureConstructorRegistry::new());
    let mut renderers = crate::CameraRenderers::default();
    renderers.set_quality_level(None).unwrap();
    app.add_resource(renderers);
    crate::config::assemble_renderers(&mut app.world, &manifest).unwrap();
    app.world
        .resource_mut::<crate::CameraRenderers>()
        .set_quality_level(Some(0))
        .unwrap();

    app.run_frame(acacia_ecs::FrameExecution::UpdateOnly);

    let renderers = app.world.resource::<crate::CameraRenderers>();
    assert_eq!(renderers.assembled_quality_level(), Some(0));
}

#[cfg(feature = "dimension-3d")]
mod teleport;
